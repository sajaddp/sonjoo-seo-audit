use super::*;
mod aipref;
use std::collections::HashMap;
fn html(f: &crate::context::FetchedPage) -> bool {
    matches!(
        media_type(f).as_str(),
        "text/html" | "application/xhtml+xml"
    ) || re(r"(?i)^\s*(?:<!doctype html|<html[\s>])").is_match(&f.html)
}
fn probe(
    ctx: &Context,
    rule_id: &str,
    url: &str,
    markdown: bool,
) -> Option<crate::context::FetchedPage> {
    if !ctx.rule_enabled(rule_id) {
        return None;
    }
    let h: Vec<(&str, &str)> = if markdown {
        vec![("Accept", "text/markdown"), ("Range", "bytes=0-16383")]
    } else {
        vec![("Range", "bytes=0-16383")]
    };
    ctx.fetch_url_with_headers(url, &h).ok().map(|mut f| {
        if f.status == 206 {
            f.status = 200
        }
        f
    })
}
fn markdown(f: &crate::context::FetchedPage) -> bool {
    if f.status != 200 || html(f) || f.html.trim().is_empty() {
        return false;
    }
    let kind = media_type(f);
    matches!(kind.as_str(), "text/markdown" | "text/x-markdown")
        || (matches!(kind.as_str(), "text/plain" | "")
            && re(r"(?m)^ {0,3}#{1,6}\s+\S").is_match(&f.html))
}
fn media_type(f: &crate::context::FetchedPage) -> String {
    f.headers
        .get("content-type")
        .and_then(|value| value.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}
fn optional_probe_unavailable(response: Option<&crate::context::FetchedPage>) -> bool {
    response.is_none_or(|f| !matches!(f.status, 200 | 404 | 410))
}
fn agent_manifest(f: &crate::context::FetchedPage) -> bool {
    f.status == 200
        && !html(f)
        && serde_json::from_str::<Value>(&f.html)
            .is_ok_and(|value| value.as_object().is_some_and(|object| !object.is_empty()))
}
pub(super) fn run(ctx: &Context) -> Vec<Value> {
    let elements = strings(constants("geo/semantic-html.ts", "SEMANTIC_ELEMENTS"));
    let mut found = Vec::new();
    let mut counts = json!({});
    for tag in &elements {
        let count = ctx.count(tag);
        if count > 0 {
            found.push(tag);
            counts[tag] = json!(count);
        }
    }
    let count = found.len();
    let semantic = pass(
        "geo-semantic-html",
        format!("Semantic HTML inventory: {count} distinct element types detected"),
        json!({"found":found,"foundCount":count,"elementCounts":counts,"totalSemanticChecked":elements.len()}),
    );
    let page = ctx.document_url();
    let origin = page.origin().ascii_serialization();
    let path = page.path();
    let markdown_page = if path == "/" || path.is_empty() {
        not_measured(
            "geo-markdown-page",
            "The origin root is checked by the Markdown response rule",
            json!({"root":true}),
            "not-applicable",
        )
    } else {
        let sibling = format!("{origin}{}.md", path.trim_end_matches('/'));
        markdown_representation(ctx, "geo-markdown-page", page.as_str(), &sibling, false)
    };
    vec![
        semantic,
        structure(ctx),
        bots(ctx),
        llms(ctx),
        schema_drift(ctx),
        signals(ctx),
        aipref::audit(ctx),
        noai(ctx),
        agents_file(ctx, &origin),
        manifests(ctx, &origin),
        license(ctx),
        markdown_representation(
            ctx,
            "geo-markdown-response",
            &format!("{origin}/"),
            &format!("{origin}/index.md"),
            true,
        ),
        markdown_page,
        payment(ctx),
    ]
}

fn agents_file(ctx: &Context, origin: &str) -> Value {
    const ID: &str = "geo-agents-md";
    let paths = ["/AGENTS.md", "/.well-known/AGENTS.md", "/docs/AGENTS.md"];
    let mut html_fallbacks = Vec::new();
    let mut unavailable = false;
    for path in paths {
        let response = probe(ctx, ID, &format!("{origin}{path}"), false);
        if let Some(f) = response.as_ref() {
            if f.status == 200 && (html(f) || standalone_html_fragment(&f.html)) {
                html_fallbacks.push(path);
            } else if markdown(f)
                || (f.status == 200 && media_type(f) == "text/plain" && !f.html.trim().is_empty())
            {
                return pass(
                    ID,
                    format!("AGENTS.md text found at {path}"),
                    json!({"path":path}),
                );
            }
        }
        unavailable |= optional_probe_unavailable(response.as_ref());
    }
    let details = json!({"paths":paths,"htmlFallbacks":html_fallbacks});
    if unavailable {
        not_measured(
            ID,
            "Could not check every AGENTS.md probe path",
            details,
            "could-not-verify",
        )
    } else {
        not_measured(
            ID,
            "No AGENTS.md text detected at the probed paths",
            details,
            "not-applicable",
        )
    }
}

fn standalone_html_fragment(body: &str) -> bool {
    let body = body.trim_start_matches('\u{feff}').trim();
    if !body.starts_with('<') {
        return false;
    }
    if re(r"(?i)^<(?:!doctype\s+html|html|head|body)\b").is_match(body) {
        return true;
    }
    let fragment = scraper::Html::parse_fragment(body);
    let root = fragment.root_element();
    // Markdown can include raw HTML. Treat markup without surrounding text as a fallback.
    let mut has_html = false;
    for node in root.children() {
        match node.value() {
            scraper::Node::Text(text) if !text.trim().is_empty() => return false,
            scraper::Node::Comment(_) => has_html = true,
            scraper::Node::Element(element) => {
                let name = element.name();
                // Angle-bracket autolinks can parse as unknown elements.
                if name.contains([':', '@', '.']) {
                    return false;
                }
                has_html = true;
            }
            _ => {}
        }
    }
    has_html
}

fn manifests(ctx: &Context, origin: &str) -> Value {
    const ID: &str = "geo-well-known";
    let paths = [
        "/.well-known/mcp.json",
        "/.well-known/agent-card.json",
        "/.well-known/agent.json",
        "/.well-known/ai-plugin.json",
    ];
    let mut found = Vec::new();
    let mut unavailable = Vec::new();
    let mut html_fallbacks = Vec::new();
    let mut unrecognized_payloads = Vec::new();
    for path in paths {
        let response = probe(ctx, ID, &format!("{origin}{path}"), false);
        if response.as_ref().is_some_and(agent_manifest) {
            found.push(path);
        } else if response
            .as_ref()
            .is_some_and(|f| f.status == 200 && html(f))
        {
            html_fallbacks.push(path);
        } else if optional_probe_unavailable(response.as_ref()) {
            unavailable.push(path);
        } else if response.as_ref().is_some_and(|f| f.status == 200) {
            unrecognized_payloads.push(path);
        }
    }
    let details = json!({"paths":paths,"found":found,"unavailable":unavailable,"htmlFallbacks":html_fallbacks,"unrecognizedPayloads":unrecognized_payloads,
        "note":"JSON objects at these paths are probes for optional integrations. Protocol conformance was not checked."});
    if !found.is_empty() {
        pass(
            ID,
            format!(
                "JSON objects found at agent integration paths: {}",
                found.join(", ")
            ),
            details,
        )
    } else if !unavailable.is_empty() {
        not_measured(
            ID,
            "Could not check every agent integration probe path",
            details,
            "could-not-verify",
        )
    } else {
        not_measured(
            ID,
            "No JSON object detected at the probed agent integration paths",
            details,
            "not-applicable",
        )
    }
}

fn payment(ctx: &Context) -> Value {
    const ID: &str = "geo-pay-per-crawl";
    let headers: Vec<_> = ["pay", "crawler-price", "x-crawler-price"]
        .into_iter()
        .filter(|header| {
            ctx.header(header)
                .is_some_and(|value| !value.trim().is_empty())
        })
        .collect();
    let payment_link = ctx.header("link").is_some_and(|value| {
        crate::rules::group1::link_target_with_relation(value, "payment").is_some()
    });
    let details = json!({"statusCode":ctx.status,"terms":!headers.is_empty() || payment_link,
        "observedHeaders":headers,"paymentLink":payment_link});
    if ctx.status != 402 {
        not_measured(
            ID,
            "The response did not use HTTP 402",
            details,
            "not-applicable",
        )
    } else {
        pass(
            ID,
            "HTTP 402 observed. Review any provider-specific payment metadata separately.",
            details,
        )
    }
}
fn markdown_representation(
    ctx: &Context,
    id: &str,
    page: &str,
    sibling: &str,
    root: bool,
) -> Value {
    let negotiated = probe(ctx, id, page, true);
    if negotiated.as_ref().is_some_and(|f| {
        markdown(f) && matches!(media_type(f).as_str(), "text/markdown" | "text/x-markdown")
    }) {
        return pass(
            id,
            if root {
                "Root responds with Markdown"
            } else {
                "This URL responds with Markdown"
            },
            json!({"via":"accept"}),
        );
    }
    let file = probe(ctx, id, sibling, false);
    if file.as_ref().is_some_and(markdown) {
        return pass(
            id,
            format!("{sibling} is available"),
            json!({"via":if root {"index.md"} else {"sibling"}}),
        );
    }
    let details = json!({
        "requestedUrl":page,"alternateUrl":sibling,
        "negotiatedStatus":negotiated.as_ref().map(|f| f.status),
        "alternateStatus":file.as_ref().map(|f| f.status),
        "alternateIsHtml":file.as_ref().is_some_and(html),
    });
    let negotiation_unavailable = negotiated
        .as_ref()
        .is_none_or(|f| !matches!(f.status, 200 | 404 | 406 | 410));
    if negotiation_unavailable || optional_probe_unavailable(file.as_ref()) {
        not_measured(
            id,
            "Could not verify a Markdown representation",
            details,
            "could-not-verify",
        )
    } else {
        not_measured(
            id,
            "No Markdown representation detected at the probed URLs",
            details,
            "not-applicable",
        )
    }
}
fn structure(ctx: &Context) -> Value {
    let heading_order: Vec<_> = ctx
        .select("h1,h2,h3,h4,h5,h6")
        .iter()
        .filter_map(|element| element.value().name()[1..].parse::<u64>().ok())
        .collect();
    let mut heading_levels = heading_order.clone();
    heading_levels.sort_unstable();
    heading_levels.dedup();
    use unicode_segmentation::UnicodeSegmentation;
    let paragraph_words = ctx.select("p").into_iter().try_fold(0, |count, element| {
        let paragraph = text(element);
        (!crate::context::needs_word_dictionary(&paragraph))
            .then(|| count + paragraph.unicode_words().count())
    });
    let main_count = ctx.count("main,[role=main]");
    let article_count = ctx.count("article");
    let lists = ctx.has("ul,ol,dl");
    let tables = ctx.has("table");
    pass(
        "geo-content-structure",
        "Recorded page headings, content landmarks, paragraphs, lists, and tables",
        json!({"headingOrder":heading_order,"headingLevels":heading_levels,
            "mainLandmarkCount":main_count,"articleCount":article_count,"paragraphWordCount":paragraph_words,
            "hasLists":lists,"hasTables":tables}),
    )
}
fn blocked(robots: &str, bots: &[String], url: &url::Url) -> Vec<String> {
    bots.iter()
        .filter(|bot| {
            !crate::crawler::RobotsMatcher::for_product(robots, bot)
                .decision(url.as_str())
                .0
        })
        .cloned()
        .collect()
}
fn bots(ctx: &Context) -> Value {
    use crate::crawler::RobotsMatcher;
    const ID: &str = "geo-ai-bot-access";
    if !ctx.rule_enabled(ID) {
        return not_measured(ID, "Rule is disabled", Value::Null, "not-applicable");
    }
    let url = ctx.document_url();
    let robots_url = format!("{}/robots.txt", url.origin().ascii_serialization());
    let response = ctx.fetch_url(&robots_url).ok();
    let status = response.as_ref().map(|f| f.status);
    let robots = match response.as_ref() {
        Some(f) if f.status == 200 && !html(f) => Some(f.html.as_str()),
        Some(f) if matches!(f.status, 404 | 410) => Some(""),
        _ => None,
    };
    let list = constants("geo/ai-bot-access.ts", "AI_BOTS_BY_PURPOSE");
    let mut access = Vec::new();
    for (group, tokens) in [
        ("search", strings(&list["citation"])),
        ("training", strings(&list["training"])),
        ("google-search-crawl", vec!["Googlebot".into()]),
    ] {
        for token in tokens {
            let (provider, purpose) = match token.as_str() {
                "OAI-SearchBot" => ("OpenAI", "search"),
                "GPTBot" => ("OpenAI", "training"),
                "ChatGPT-User" => ("OpenAI", "user-request"),
                "Googlebot" => ("Google", "google-search-crawl"),
                "Google-Extended" => ("Google", "non-search-ai-and-training"),
                "Google-CloudVertexBot" => ("Google", "site-owner-request"),
                "ClaudeBot" | "anthropic-ai" | "Claude-Web" => ("Anthropic", "training"),
                "Claude-SearchBot" => ("Anthropic", "search"),
                "Claude-User" => ("Anthropic", "user-request"),
                "PerplexityBot" => ("Perplexity", "search"),
                "Perplexity-User" => ("Perplexity", "user-request"),
                "Applebot" => ("Apple", "search"),
                "Applebot-Extended" => ("Apple", "non-crawling-training-control"),
                "meta-externalagent" | "FacebookBot" => ("Meta", group),
                "DuckAssistBot" => ("DuckDuckGo", group),
                "MistralAI-User" => ("Mistral AI", "user-request"),
                "Amazonbot" => ("Amazon", "product-improvement-and-training"),
                "Amzn-SearchBot" => ("Amazon", "search"),
                "Amzn-User" => ("Amazon", "user-request"),
                "YouBot" => ("You.com", group),
                "CCBot" => ("Common Crawl", group),
                "Bytespider" => ("ByteDance", group),
                "cohere-ai" => ("Cohere", group),
                "Diffbot" => ("Diffbot", group),
                "Timpibot" => ("Timpi", group),
                "omgili" => ("Webz.io", group),
                _ => continue,
            };
            let matcher = robots.map(|body| RobotsMatcher::for_product(body, &token));
            let decision = matcher.as_ref().map(|m| m.decision(url.as_str()));
            let directive = decision.and_then(|(allow, pattern)| {
                pattern.map(|p| format!("{}: {p}", if allow { "Allow" } else { "Disallow" }))
            });
            access.push(json!({"provider":provider,"token":token,"purpose":purpose,
                "state":match decision { Some((true,_))=>"allowed", Some((false,_))=>"blocked", None=>"unavailable" },
                "directive":directive}));
        }
    }
    let search = access.iter().filter(|row| {
        matches!(
            row["purpose"].as_str(),
            Some("search" | "google-search-crawl")
        )
    });
    let total = search.clone().count();
    let blocked = search.filter(|row| row["state"] == "blocked").count();
    let mut evidence = json!({"auditedUrl":ctx.url.as_str(),"evaluatedUrl":url.as_str(),"robotsTxtUrl":robots_url,"robotsStatus":status,"access":access,
        "googleSearchAiControl":"Googlebot controls crawl access for Search. Site owners manage the separate Search generative AI control in Search Console.",
        "note":"States describe generic robots.txt matching for the listed tokens. Providers can use separate fallback rules, usage controls, or user-triggered fetch policies. Inclusion, indexing, and citations require separate evidence."});
    if robots.is_none() {
        not_measured(
            ID,
            "Could not verify robots.txt for this URL",
            evidence,
            "could-not-verify",
        )
    } else if blocked == 0 {
        pass(
            ID,
            "robots.txt does not disallow the tested Search crawlers for this URL",
            evidence,
        )
    } else {
        let message =
            format!("robots.txt disallows {blocked} tested Search crawler(s) for this URL");
        evidence["recommendation"] =
            json!("Review the matching rules for the search crawlers you want to allow.");
        if blocked == total {
            fail(ID, message, evidence)
        } else {
            warn(ID, message, evidence)
        }
    }
}

fn llms(ctx: &Context) -> Value {
    if !ctx.rule_enabled("geo-llms-txt") {
        return Value::Null;
    }
    let mut links = Vec::new();
    let mut row = if let Some(row) = ctx.external_link_check.get("llms") {
        links = ctx.external_link_check["markdown"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        row.clone()
    } else {
        inspect_llms(ctx, &mut links)
    };
    if !links.is_empty() {
        let broken = links
            .iter()
            .filter(|link| crate::external::broken_reference(link))
            .count();
        let unchecked = links
            .iter()
            .filter(|link| link["state"] == "unmeasured")
            .count();
        row["details"]["brokenLinkCount"] = json!(broken);
        row["details"]["uncheckedLinkCount"] = json!(unchecked);
        if broken > 0 {
            let noun = if broken == 1 { "link" } else { "links" };
            let problem = format!("Review {broken} invalid or broken Markdown {noun} in llms.txt");
            let message = if row["status"] == "warn" {
                format!("{}. {problem}", row["message"].as_str().unwrap_or_default())
            } else {
                problem
            };
            row["status"] = json!("warn");
            row["message"] = json!(message);
        }
        row["details"]["declaredLinks"] = Value::Array(links);
    }
    row
}

pub(crate) fn inspect_llms(ctx: &Context, declared: &mut Vec<Value>) -> Value {
    const ID: &str = "geo-llms-txt";
    if !ctx.rule_enabled(ID) {
        return not_measured(ID, "Rule is disabled", Value::Null, "not-applicable");
    }
    let page = ctx.document_url();
    let root = format!("{}/llms.txt", page.origin().ascii_serialization());
    let mut links = Vec::new();
    for e in ctx.select("link[href], a[href], meta[name=llms][content]") {
        let rel = e.value().attr("rel").unwrap_or("");
        let marked = rel
            .split_ascii_whitespace()
            .any(|r| r.eq_ignore_ascii_case("llms"))
            || e.value().name() == "meta";
        let value = e
            .value()
            .attr("href")
            .or_else(|| e.value().attr("content"))
            .unwrap_or("")
            .trim();
        let resolved = page
            .join(value)
            .ok()
            .filter(|url| crate::context::validate_url(url.as_str()).is_ok());
        if value.is_empty()
            || (!marked
                && !resolved
                    .as_ref()
                    .is_some_and(|url| url.path().ends_with("/llms.txt")))
        {
            continue;
        }
        let link = resolved.map(|mut u| {
            u.set_fragment(None);
            u.to_string()
        });
        if !links.iter().any(|(raw, _)| raw == value) {
            links.push((value.to_owned(), link));
        }
    }
    let mut inspect = |address: &str| {
        let mut evidence = json!({"url":address,"state":"unavailable"});
        if let Ok(f) = ctx.fetch_url(address) {
            evidence["httpStatus"] = json!(f.status);
            evidence["finalUrl"] = json!(f.url.as_str());
            if f.redirect_chain.len() > 1 {
                evidence["redirectChain"] = json!(f.redirect_chain);
            }
            let opening = std::str::from_utf8(&f.bytes).ok().and_then(|body| {
                body.trim_start_matches('\u{feff}')
                    .lines()
                    .enumerate()
                    .find(|(_, line)| !line.trim().is_empty())
            });
            evidence["state"] = json!(match f.status {
                404 | 410 => "missing",
                200 if html(&f)
                    || re(
                        r"(?i)^\s*(?:<!doctype\b|<(?:head|body|title|div|main|p|script|meta)[\s>])"
                    )
                    .is_match(f.html.trim_start_matches('\u{feff}')) =>
                    "html-fallback",
                200 if opening
                    .and_then(|(_, line)| line.trim().strip_prefix('#'))
                    .is_some_and(
                        |title| title.starts_with([' ', '\t']) && !title.trim().is_empty()
                    ) =>
                    "title-detected",
                200 => "invalid-format",
                _ => "unavailable",
            });
            if matches!(
                evidence["state"].as_str(),
                Some("title-detected" | "invalid-format")
            ) {
                if let Some((index, _)) = opening {
                    evidence["openingLine"] = json!(index + 1);
                }
                // A reference can redirect back to the file already inspected.
                if declared.iter().any(|link| link["source"] == f.url.as_str()) {
                    return evidence;
                }
                let pattern =
                    re(r#"^\s*[-*+]\s+\[[^\]\n]+\]\(<?([^\s>]+?)>?(?:\s+"[^"]*")?\)\s*(?::|$)"#);
                let mut fenced = false;
                for (i, line) in f.html.lines().enumerate() {
                    if declared.len() >= 16 {
                        break;
                    }
                    if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~")
                    {
                        fenced = !fenced;
                        continue;
                    }
                    if !fenced && let Some(cap) = pattern.captures(line) {
                        declared.push(crate::external::reference(
                            &f.url,
                            "markdown",
                            i + 1,
                            &cap[1],
                        ));
                    }
                }
            }
        }
        evidence
    };
    let direct = inspect(&root);
    let references: Vec<_> = links
        .iter()
        .take(8)
        .map(|(raw, url)| {
            let mut result = match url.as_deref() {
                Some(url) if url == root => direct.clone(),
                Some(url) => inspect(url),
                None => json!({"state":"invalid-url"}),
            };
            result["reference"] = json!(raw);
            result
        })
        .collect();
    let broken = references.iter().any(|row| {
        matches!(
            row["state"].as_str(),
            Some("invalid-url" | "missing" | "invalid-format" | "html-fallback")
        )
    });
    let state = direct["state"].as_str().unwrap_or("unavailable");
    let referenced_title = references
        .iter()
        .any(|row| row["state"] == "title-detected");
    let reference_unavailable = references.iter().any(|row| row["state"] == "unavailable");
    let details = json!({"auditedUrl":ctx.url.as_str(),"direct":direct,"references":references,"referenceCount":links.len(),"checkedReferences":references.len(),"informational":true,
        "note":"llms.txt is an optional proposal. This check probes files and looks for a Markdown H1."});
    if broken {
        warn(
            ID,
            if state == "invalid-format" {
                "Missing opening Markdown H1 at /llms.txt. Check the page’s llms.txt reference"
            } else if references
                .iter()
                .any(|file| file["state"] == "invalid-format")
            {
                "Missing opening Markdown H1 in a referenced llms.txt file"
            } else {
                "A page reference to llms.txt did not return a Markdown file"
            },
            details,
        )
    } else {
        match state {
            "title-detected" => pass(ID, "Markdown H1 detected at /llms.txt", details),
            "invalid-format" => warn(ID, "Missing opening Markdown H1 at /llms.txt", details),
            _ if referenced_title => {
                pass(ID, "Markdown H1 detected at a referenced llms.txt", details)
            }
            "unavailable" => {
                not_measured(ID, "Could not check /llms.txt", details, "could-not-verify")
            }
            _ if reference_unavailable => not_measured(
                ID,
                "Could not check a page reference to llms.txt",
                details,
                "could-not-verify",
            ),
            "html-fallback" => not_measured(
                ID,
                "/llms.txt returned an HTML fallback",
                details,
                "not-applicable",
            ),
            _ => not_measured(ID, "No file found at /llms.txt", details, "not-applicable"),
        }
    }
}
fn graph_nodes<'a>(value: &'a Value, nodes: &mut Vec<&'a Value>) {
    if let Some(list) = value.as_array() {
        for item in list {
            graph_nodes(item, nodes);
        }
    } else if value.is_object() {
        if value.get("@type").is_some() || value.get("@id").is_some() {
            nodes.push(value);
        }
        if let Some(graph) = value.get("@graph") {
            graph_nodes(graph, nodes);
        }
    }
}

fn schema_types(node: &Value) -> impl Iterator<Item = &str> {
    let value = &node["@type"];
    value
        .as_str()
        .into_iter()
        .chain(
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .filter_map(|kind| kind.rsplit(['/', ':']).next())
}

fn is_article(kind: &str) -> bool {
    kind.ends_with("Article") || matches!(kind, "BlogPosting" | "LiveBlogPosting" | "Report")
}

fn primary_content_type(node: &Value) -> Option<&str> {
    schema_types(node).find(|kind| {
        is_article(kind)
            || matches!(
                *kind,
                "Product"
                    | "ProductGroup"
                    | "Recipe"
                    | "HowTo"
                    | "Event"
                    | "JobPosting"
                    | "SoftwareApplication"
                    | "Course"
                    | "Book"
                    | "VideoObject"
                    | "PodcastEpisode"
            )
    })
}

fn entity_url(value: &Value, page: &url::Url) -> Option<url::Url> {
    let id = value
        .as_str()
        .or_else(|| value["@id"].as_str())
        .or_else(|| value["url"].as_str())?;
    page.join(id).ok()
}

fn describes_page(value: &Value, page: &url::Url) -> bool {
    let matches_document = |mut url: url::Url| {
        url.set_fragment(None);
        url == *page
    };
    entity_url(value, page).is_some_and(matches_document)
        || value["url"]
            .as_str()
            .and_then(|address| page.join(address).ok())
            .is_some_and(matches_document)
}

fn resolve_entity<'a>(value: &'a Value, nodes: &[&'a Value], page: &url::Url) -> Option<&'a Value> {
    let inline = (value["@type"].is_string() || value["@type"].is_array()).then_some(value);
    let fields = |entity: &Value| entity.as_object().map_or(0, serde_json::Map::len);
    let definition = entity_url(value, page).and_then(|id| {
        nodes
            .iter()
            .copied()
            .filter(|node| entity_url(node, page).as_ref() == Some(&id))
            .max_by_key(|node| fields(node))
    });
    inline
        .into_iter()
        .chain(definition)
        .max_by_key(|node| fields(node))
}

fn entity_values(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .chain((!value.is_array() && !value.is_null()).then_some(value))
}

fn unique_entity<'a>(
    entities: impl Iterator<Item = &'a Value>,
    page: &url::Url,
) -> Result<Option<&'a Value>, ()> {
    let mut unique = None;
    for entity in entities {
        if let Some(first) = unique {
            if first != entity
                && !entity_url(first, page)
                    .is_some_and(|id| entity_url(entity, page).as_ref() == Some(&id))
            {
                return Err(());
            }
        } else {
            unique = Some(entity);
        }
    }
    Ok(unique)
}

fn primary_entity<'a>(nodes: &[&'a Value], page: &url::Url) -> Option<&'a Value> {
    let page_nodes = nodes
        .iter()
        .copied()
        .filter(|node| schema_types(node).any(|kind| kind.ends_with("Page") || kind == "WebPage"));
    // An unidentified page node is only usable when no URL contradicts its scope.
    let explicit = page_nodes
        .filter(|node| entity_url(node, page).is_none() || describes_page(node, page))
        .flat_map(|node| entity_values(&node["mainEntity"]))
        .filter_map(|value| resolve_entity(value, nodes, page));
    if let Some(primary) = unique_entity(explicit, page).ok()? {
        return Some(primary);
    }
    let related = nodes.iter().copied().filter(|node| {
        primary_content_type(node).is_some()
            && entity_values(&node["mainEntityOfPage"]).any(|value| describes_page(value, page))
    });
    if let Some(primary) = unique_entity(related, page).ok()? {
        return Some(primary);
    }
    unique_entity(
        nodes.iter().copied().filter(|node| {
            primary_content_type(node).is_some()
                && (node["mainEntityOfPage"].is_null()
                    || entity_values(&node["mainEntityOfPage"])
                        .any(|value| describes_page(value, page)))
        }),
        page,
    )
    .ok()
    .flatten()
}

fn visible_words(input: &str) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation;
    crate::context::fold_text(input)
        .unicode_words()
        .map(str::to_owned)
        .collect()
}

fn contains_visible_phrase(words: &[String], value: &str) -> bool {
    let phrase = visible_words(value);
    !phrase.is_empty() && words.windows(phrase.len()).any(|window| window == phrase)
}

fn schema_drift(ctx: &Context) -> Value {
    const ID: &str = "geo-schema-drift";
    let mut page_url = ctx.document_url().into_owned();
    page_url.set_fragment(None);
    let rendered = ctx
        .rendered_html
        .as_deref()
        .filter(|html| !html.is_empty())
        .map(|html| Context::from_html(page_url.as_str(), html));
    let doc = rendered.as_ref().unwrap_or(ctx);
    let scripts = json_scripts_in(doc, ctx);
    let mut nodes = Vec::new();
    for value in scripts.iter().flatten() {
        graph_nodes(value, &mut nodes);
    }
    let Some(primary) = primary_entity(&nodes, &page_url) else {
        return not_measured(
            ID,
            "No unambiguous primary JSON-LD entity on this page",
            json!({"jsonLdCount":scripts.len(),"parsedSchemas":nodes.len()}),
            "not-applicable",
        );
    };
    let kind = primary_content_type(primary).or_else(|| schema_types(primary).next());
    let article = kind.is_some_and(is_article);
    let excluded = Selector::parse(
        "script,style,noscript,template,[hidden],[aria-hidden=true],nav,footer,aside,svg",
    )
    .unwrap();
    let body_text = doc.text_with_block_boundaries(&excluded);
    let segmentation_limited = crate::context::needs_word_dictionary(&body_text);
    let body = visible_words(&body_text);
    let mut headings = doc
        .select("main h1,article h1,[role=main] h1")
        .into_iter()
        .filter(|heading| {
            !excluded.matches(heading)
                && !heading
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .any(|parent| excluded.matches(&parent))
        })
        .map(|heading| visible_words(&text(heading)))
        .filter(|words| !words.is_empty());
    let title = headings.next().filter(|_| headings.next().is_none());
    let mut fields = Vec::new();
    let headline = article.then(|| primary["headline"].as_str()).flatten();
    if let Some(value) = headline
        .or_else(|| primary["name"].as_str())
        .filter(|s| !s.trim().is_empty())
    {
        fields.push((
            if headline.is_some() {
                "headline"
            } else {
                "name"
            },
            value,
        ));
    }
    if article {
        for author in entity_values(&primary["author"]) {
            let name = author["name"]
                .as_str()
                .or_else(|| resolve_entity(author, &nodes, &page_url)?["name"].as_str())
                .or_else(|| {
                    author
                        .as_str()
                        .filter(|value| !value.contains("://") && !value.starts_with(['#', '/']))
                });
            if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
                fields.push(("author.name", name));
            }
        }
    }
    let mut details = json!({
        "jsonLdCount":scripts.len(),"primaryEntityType":kind,
        "primaryEntityId":primary["@id"].as_str(),"totalChecks":fields.len(),
    });
    if fields.is_empty() || body.is_empty() {
        return not_measured(
            ID,
            "No visible primary-entity fields could be compared",
            details,
            "could-not-verify",
        );
    }
    let (consistent, drift): (Vec<_>, Vec<_>) =
        fields.iter().copied().partition(|(field, value)| {
            let words = if *field == "headline" {
                title.as_deref().unwrap_or(&body)
            } else {
                &body
            };
            contains_visible_phrase(words, value)
        });
    details["consistentFields"] = json!(
        consistent
            .iter()
            .map(|(field, _)| field)
            .collect::<Vec<_>>()
    );
    let (unverified, drift): (Vec<_>, Vec<_>) = drift.into_iter().partition(|(_, value)| {
        segmentation_limited || crate::context::needs_word_dictionary(value)
    });
    if !unverified.is_empty() {
        details["unverifiedFields"] = json!(
            unverified
                .iter()
                .map(|(field, _)| field)
                .collect::<Vec<_>>()
        );
    }
    details["driftFields"] = json!(
        drift
            .iter()
            .map(|(field, value)| json!({"field":field,"schemaValue":short(value,100)}))
            .collect::<Vec<_>>()
    );
    if drift.is_empty() && !unverified.is_empty() {
        not_measured(
            ID,
            "Some primary JSON-LD fields could not be compared with reliable word boundaries",
            details,
            "could-not-verify",
        )
    } else if drift.is_empty() {
        pass(
            ID,
            "Primary JSON-LD entity matches the visible page content",
            details,
        )
    } else if drift
        .iter()
        .any(|(field, _)| matches!(*field, "name" | "headline"))
    {
        details["recommendation"] =
            json!("Match the primary entity's name or headline to the visible page title.");
        fail(
            ID,
            "Primary entity name or headline is missing from visible content",
            details,
        )
    } else {
        details["recommendation"] =
            json!("Align the article's JSON-LD authors with the visible byline.");
        warn(
            ID,
            "A primary article author is missing from visible content",
            details,
        )
    }
}
fn signals(ctx: &Context) -> Value {
    const ID: &str = "geo-content-signals";
    let Some(robots) = &ctx.robots_txt else {
        return robots_unavailable(ctx, ID, "Content-Signal");
    };
    let mut declarations = Vec::new();
    let mut pairs = json!({});
    let mut differing_keys = HashSet::new();
    let mut scoped_pairs = HashMap::<String, (String, usize)>::new();
    let mut user_agents = Vec::new();
    let mut group_has_directives = false;
    let mut errors = Vec::new();
    let mut unrecognized_keys = Vec::new();
    for (index, raw) in crate::crawler::robots_lines(robots).enumerate() {
        let line = raw
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_start_matches('\u{feff}');
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let body = value.trim();
        match field.trim().to_ascii_lowercase().as_str() {
            "user-agent" if !body.is_empty() => {
                if group_has_directives {
                    user_agents.clear();
                    scoped_pairs.clear();
                    group_has_directives = false;
                }
                user_agents.push(body.to_ascii_lowercase());
                continue;
            }
            "allow" | "disallow" | "crawl-delay" | "content-usage" => {
                group_has_directives = true;
                continue;
            }
            "content-signal" => group_has_directives = true,
            _ => continue,
        }
        let line_number = index + 1;
        let mut line_pairs = json!({});
        let mut line_conflicts = HashSet::new();
        for token in body.split(',').map(str::trim) {
            if let Some(kv) = re("(?i)^([a-z0-9-]+)\\s*=\\s*([a-z0-9-]+)$").captures(token) {
                let key = kv[1].to_lowercase();
                let value = kv[2].to_lowercase();
                let valid = match key.as_str() {
                    "search" | "ai-input" | "ai-train" => matches!(value.as_str(), "yes" | "no"),
                    "use" => matches!(value.as_str(), "immediate" | "reference" | "full"),
                    _ => {
                        if !unrecognized_keys.contains(&key) {
                            unrecognized_keys.push(key);
                        }
                        continue;
                    }
                };
                if valid {
                    if line_pairs[&key].as_str().is_some_and(|old| old != value) {
                        errors.push(format!(
                            "conflicting values for {key} on line {line_number}"
                        ));
                        line_conflicts.insert(key.clone());
                    } else if let Some((old, previous_line)) = scoped_pairs.get(&key)
                        && old != &value
                    {
                        errors.push(format!(
                                "conflicting values for {key} on lines {previous_line} and {line_number}"
                            ));
                    }
                    scoped_pairs
                        .entry(key.clone())
                        .or_insert_with(|| (value.clone(), line_number));
                    if pairs[&key].as_str().is_some_and(|old| old != value) {
                        differing_keys.insert(key.clone());
                    }
                    line_pairs[&key] = json!(value);
                    pairs[&key] = json!(value);
                } else {
                    errors.push(token.to_owned());
                }
            } else {
                errors.push(if token.is_empty() {
                    "empty token".to_owned()
                } else {
                    token.to_owned()
                });
            }
        }
        for key in line_conflicts {
            line_pairs.as_object_mut().unwrap().remove(&key);
        }
        declarations.push(
            json!({"line":line_number,"value":body,"signals":line_pairs,"userAgents":user_agents}),
        );
    }
    for key in differing_keys {
        pairs.as_object_mut().unwrap().remove(&key);
    }
    let bots = ["GPTBot", "CCBot", "ClaudeBot", "Bytespider"].map(str::to_owned);
    let blocked = blocked(robots, &bots, &ctx.document_url());
    let present = !declarations.is_empty();
    let details = json!({"present":present,"signals":pairs,"declarations":declarations,"errors":errors,"unrecognizedKeys":unrecognized_keys,"blockedTrainingBots":blocked,
        "note":"Content-Signal expresses content-use preferences independently of crawl rules. Different user-agent groups may declare different values."});
    if !present {
        not_measured(
            ID,
            "robots.txt has no Content-Signal directive",
            details,
            "not-applicable",
        )
    } else if !errors.is_empty() {
        warn(
            ID,
            format!("Content-Signal declaration issue: {}", errors.join(", ")),
            details,
        )
    } else {
        pass(
            ID,
            "Content-Signal declarations detected in robots.txt",
            details,
        )
    }
}

fn noai(ctx: &Context) -> Value {
    const ID: &str = "geo-noai-signals";
    let meta = ctx
        .select("meta[name=robots i],meta[name=googlebot i]")
        .into_iter()
        .filter_map(|element| {
            Some((
                "meta",
                element.value().attr("name"),
                element.value().attr("content")?,
            ))
        });
    let headers = crate::engine::robots_header_values(ctx.header("x-robots-tag").unwrap_or(""))
        .map(|(agent, content)| ("x-robots-tag", agent, content));
    let mut directives = Vec::new();
    let mut declarations = Vec::new();
    for (source, scope, value) in meta.chain(headers) {
        for token in crate::engine::robots_directive_tokens(value) {
            if ["noai", "noimageai"].contains(&token.as_str()) {
                if !directives.contains(&token) {
                    directives.push(token.clone());
                }
                declarations.push(json!({"source":source,"scope":scope,"directive":token}));
            }
        }
    }
    let details = json!({"directives":directives,"declarations":declarations,
        "note":"These are observed preference tokens. Their interpretation depends on the provider."});
    if directives.is_empty() {
        not_measured(
            ID,
            "No noai or noimageai directive detected",
            details,
            "not-applicable",
        )
    } else {
        pass(
            ID,
            format!(
                "AI-use preference tokens detected: {}",
                directives.join(", ")
            ),
            details,
        )
    }
}

fn robots_unavailable(ctx: &Context, id: &str, directive: &str) -> Value {
    let status = ctx.robots_response_status;
    if matches!(status, Some(404 | 410)) {
        not_measured(
            id,
            format!("No robots.txt found to declare {directive}"),
            json!({"robotsStatus":status}),
            "not-applicable",
        )
    } else {
        not_measured(
            id,
            format!("Could not check robots.txt for {directive}"),
            json!({"robotsStatus":status}),
            "could-not-verify",
        )
    }
}

fn license(ctx: &Context) -> Value {
    const ID: &str = "geo-rsl-license";
    let Some(robots) = &ctx.robots_txt else {
        return robots_unavailable(ctx, ID, "License");
    };
    let mut urls = Vec::new();
    let mut observations = Vec::new();
    let mut invalid_urls = Vec::new();
    let mut unavailable = Vec::new();
    let mut broken = Vec::new();
    for raw in crate::crawler::robots_lines(robots) {
        let line = raw.trim();
        let Some(m) = re("(?i)^license:\\s*(.*)$").captures(line) else {
            continue;
        };
        let value = m[1].split_whitespace().next().unwrap_or("");
        urls.push(value.to_owned());
        let Ok(url) = crate::context::validate_url(value) else {
            invalid_urls.push(value.to_owned());
            continue;
        };
        let response = probe(ctx, ID, url.as_str(), false);
        if optional_probe_unavailable(response.as_ref()) {
            unavailable.push(value.to_owned());
        } else if response
            .as_ref()
            .is_some_and(|f| f.status != 200 || html(f))
        {
            broken.push(value.to_owned());
        }
        observations.push(
            json!({"url":value,"httpStatus":response.as_ref().map(|f| f.status),
            "mediaType":response.as_ref().map(media_type)}),
        );
    }
    let details = json!({"urls":urls,"observations":observations,"invalidUrls":invalid_urls,"unavailable":unavailable,"broken":broken,
        "note":"Only robots.txt declarations and HTTP responses were inspected. Licensing terms and their applicability require separate review."});
    if urls.is_empty() {
        not_measured(
            ID,
            "robots.txt has no License directive",
            details,
            "not-applicable",
        )
    } else if !invalid_urls.is_empty() || !broken.is_empty() {
        warn(
            ID,
            "A robots.txt License declaration has an invalid URL, missing target, or HTML response",
            details,
        )
    } else if !unavailable.is_empty() {
        not_measured(
            ID,
            "Could not check every declared License target",
            details,
            "could-not-verify",
        )
    } else {
        pass(ID, "Declared License URLs returned HTTP responses", details)
    }
}

#[cfg(test)]
mod schema_drift_tests {
    use super::*;

    #[test]
    fn checks_the_article_and_its_author_without_checking_publisher_metadata() {
        let article = |headline: &str| {
            format!(
                r##"
          <main><h1>Restoring a Water Garden</h1><p>By <span>Ali Example</span></p>
          <p>Also read Restoring a Water Fountain.</p></main>
          <script type="application/ld+json">
          {{"@graph":[
            {{"@id":"#page","@type":"WebPage","mainEntity":{{"@id":"#article","@type":"NewsArticle"}}}},
            {{"@id":"#article","@type":"NewsArticle","headline":"{headline}",
               "description":"An editorial summary that is not shown verbatim.",
               "author":{{"@id":"#author","@type":"Person"}},"publisher":{{"@id":"#publisher"}}}},
            {{"@id":"#publisher","@type":"Organization","name":"Invisible Press"}},
            {{"@id":"#author","@type":"Person","name":"Ali Example"}}
          ]}}
          </script>"##
            )
        };
        let test = |headline| {
            schema_drift(&Context::from_html(
                "https://example.com/garden",
                &article(headline),
            ))
        };
        let good = test("Restoring a Water Garden");
        assert_eq!(good["status"], "pass", "{good}");
        assert_eq!(good["details"]["totalChecks"], 2);
        assert_eq!(good["details"]["primaryEntityId"], "#article");
        let bad = test("Restoring a Water Fountain");
        assert_eq!(bad["status"], "fail", "{bad}");
        assert_eq!(bad["details"]["driftFields"][0]["field"], "headline");
    }

    #[test]
    fn multiple_unrelated_articles_are_not_treated_as_primary() {
        let ctx = Context::from_html(
            "https://example.com/",
            r#"
          <h1>Recent stories</h1>
          <script type="application/ld+json">[
            {"@type":"Article","headline":"Story A"},
            {"@type":"Article","headline":"Story B"}
          ]</script>"#,
        );
        assert_eq!(schema_drift(&ctx)["status"], "not-measured");
    }
}
