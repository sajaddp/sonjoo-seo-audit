use super::*;
fn html(f: &crate::context::FetchedPage) -> bool {
    f.headers
        .get("content-type")
        .is_some_and(|s| s.to_lowercase().contains("text/html"))
        || re(r"(?i)^\s*(?:<!doctype html|<html[\s>])").is_match(&f.html)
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
    let kind = f
        .headers
        .get("content-type")
        .and_then(|value| value.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(kind.as_str(), "text/markdown" | "text/x-markdown")
        || (matches!(kind.as_str(), "text/plain" | "")
            && re(r"(?m)^ {0,3}#{1,6}\s+\S").is_match(&f.html))
}
fn probe_unavailable(response: Option<&crate::context::FetchedPage>) -> bool {
    response.is_none_or(|f| f.status == 429 || f.status >= 500)
}
fn agent_manifest(f: &crate::context::FetchedPage) -> bool {
    f.status == 200
        && !html(f)
        && serde_json::from_str::<Value>(&f.html)
            .ok()
            .is_some_and(|value| value.as_object().is_some_and(|object| !object.is_empty()))
}
pub(super) fn run(ctx: &Context) -> Vec<Value> {
    let found: Vec<_> = strings(&constants("geo/semantic-html.ts", "SEMANTIC_ELEMENTS"))
        .into_iter()
        .filter(|s| ctx.count(s) > 0)
        .collect();
    let recommended = strings(&constants("geo/semantic-html.ts", "RECOMMENDED_ELEMENTS"));
    let missing: Vec<_> = recommended
        .into_iter()
        .filter(|s| !found.contains(s))
        .collect();
    let mut counts = json!({});
    for s in &found {
        counts[s] = json!(ctx.count(s))
    }
    let n = found.len();
    let mut d = json!({"found":found,"foundCount":n,"elementCounts":counts,"missingRecommended":missing,"totalSemanticChecked":13});
    let semantic = if n >= 5 {
        pass(
            "geo-semantic-html",
            format!("Excellent semantic HTML structure ({n} distinct semantic elements found)"),
            d,
        )
    } else if n >= 3 {
        warn(
            "geo-semantic-html",
            format!(
                "Good semantic structure ({n} elements), could improve by adding: {}",
                if missing.is_empty() {
                    "more semantic elements".to_owned()
                } else {
                    missing.join(", ")
                }
            ),
            d,
        )
    } else {
        d["recommendation"]=json!("Add semantic elements like <main>, <article>, <header>, <footer>, and <nav> to help AI understand your content structure");
        fail("geo-semantic-html",format!("Poor semantic HTML - AI systems struggle to parse content (only {n} semantic element(s) found)"),d)
    };
    let mut out = vec![
        semantic,
        structure(ctx),
        bots(ctx),
        llms(ctx),
        schema_drift(ctx),
        signals(ctx),
        noai(ctx),
    ];
    let origin = ctx.url.origin().ascii_serialization();
    let paths = ["/AGENTS.md", "/.well-known/AGENTS.md", "/docs/AGENTS.md"];
    let probes: Vec<_> = paths
        .iter()
        .map(|p| {
            (
                *p,
                probe(ctx, "geo-agents-md", &format!("{origin}{p}"), false),
            )
        })
        .collect();
    out.push(if let Some((path,_))=probes.iter().find(|(_,f)|f.as_ref().is_some_and(markdown)){pass("geo-agents-md",format!("AGENTS.md found at {path}"),json!({"path":path}))}else if let Some((path,_))=probes.iter().find(|(_,f)|f.as_ref().is_some_and(|f|f.status==200&&html(f))){warn("geo-agents-md",format!("{path} returned an HTML document instead of the instructions file"),json!({"path":path,"recommendation":"Serve AGENTS.md as text or Markdown, not the site HTML fallback."}))}else if probes.iter().any(|(_, f)|probe_unavailable(f.as_ref())){not_measured("geo-agents-md","Could not verify AGENTS.md at the usual paths",json!({"paths":paths}),"could-not-verify")}else{warn("geo-agents-md","No AGENTS.md at the usual paths",json!({"paths":paths,"recommendation":"Add /AGENTS.md describing how an agent should use this site."}))});
    let manifests = [
        "/.well-known/mcp.json",
        "/.well-known/agent-card.json",
        "/.well-known/agent.json",
    ];
    let manifest_probes = manifests
        .iter()
        .map(|path| {
            (
                *path,
                probe(ctx, "geo-well-known", &format!("{origin}{path}"), false),
            )
        })
        .collect::<Vec<_>>();
    let found = manifest_probes
        .iter()
        .filter(|(_, response)| response.as_ref().is_some_and(agent_manifest))
        .map(|(path, _)| *path)
        .collect::<Vec<_>>();
    out.push(if !found.is_empty(){pass("geo-well-known",format!("Agent manifest found: {}",found.join(", ")),json!({"found":found}))}else if manifest_probes.iter().any(|(_, response)|probe_unavailable(response.as_ref())){not_measured("geo-well-known","Could not verify .well-known agent manifests",json!({"paths":manifests}),"could-not-verify")}else if probe(ctx,"geo-well-known",&format!("{origin}/.well-known/ai-plugin.json"),false).as_ref().is_some_and(agent_manifest){warn("geo-well-known","Only a legacy ai-plugin.json manifest was found",json!({"found":["/.well-known/ai-plugin.json"],"recommendation":"Replace the ChatGPT plugin file with an MCP server card or an agent card."}))}else{warn("geo-well-known","No MCP or agent-card manifest under .well-known",json!({"found":[],"recommendation":"Publish /.well-known/mcp.json or /.well-known/agent-card.json if agents should call this site."}))});
    out.push(license(ctx));
    out.push(markdown_representation(
        ctx,
        "geo-markdown-response",
        &format!("{origin}/"),
        &format!("{origin}/index.md"),
        true,
    ));
    let path = ctx.url.path();
    out.push(if path == "/" || path.is_empty() {
        pass(
            "geo-markdown-page",
            "The origin root is checked by the Markdown response rule",
            json!({"root":true}),
        )
    } else {
        let sibling = format!("{origin}{}.md", path.trim_end_matches('/'));
        markdown_representation(ctx, "geo-markdown-page", ctx.url.as_str(), &sibling, false)
    });
    let terms = ["pay", "crawler-price", "x-crawler-price"]
        .iter()
        .any(|h| ctx.header(h).is_some_and(|s| !s.trim().is_empty()))
        || ctx.header("link").is_some_and(|value| {
            re(r#"(?i)(?:^|;)\s*rel\s*=\s*(?:"([^"]*)"|([^;,\s]+))"#)
                .captures_iter(value)
                .any(|m| {
                    m.get(1).or_else(|| m.get(2)).is_some_and(|relation| {
                        relation
                            .as_str()
                            .split_ascii_whitespace()
                            .any(|token| token.eq_ignore_ascii_case("payment"))
                    })
                })
        });
    out.push(if ctx.status!=402{pass("geo-pay-per-crawl","The response is not a pay-per-crawl challenge",json!({"statusCode":ctx.status,"terms":terms}))}else if terms{pass("geo-pay-per-crawl","HTTP 402 includes payment terms",json!({"statusCode":402,"terms":true}))}else{warn("geo-pay-per-crawl","HTTP 402 does not say how a crawler can pay",json!({"statusCode":402,"terms":false,"recommendation":"Add a Pay or Crawler-Price header, or a Link with rel=payment, to the 402 response."}))});
    out
}
fn markdown_representation(
    ctx: &Context,
    id: &str,
    page: &str,
    sibling: &str,
    root: bool,
) -> Value {
    let negotiated = probe(ctx, id, page, true);
    if negotiated.as_ref().is_some_and(markdown) {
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
    let mut details = json!({"requestedUrl":page,"alternateUrl":sibling,"negotiatedStatus":negotiated.as_ref().map(|f| f.status),"alternateStatus":file.as_ref().map(|f| f.status)});
    if probe_unavailable(negotiated.as_ref()) || probe_unavailable(file.as_ref()) {
        not_measured(
            id,
            "Could not verify a Markdown representation",
            details,
            "could-not-verify",
        )
    } else {
        details["recommendation"] =
            json!("Answer Accept: text/markdown or publish a Markdown sibling.");
        warn(id, "No Markdown representation was detected", details)
    }
}
fn structure(ctx: &Context) -> Value {
    let mut present = vec![];
    let mut missing = vec![];
    let mut levels: Vec<_> = ctx
        .select("h1,h2,h3,h4,h5,h6")
        .iter()
        .filter_map(|e| e.value().name()[1..].parse::<u64>().ok())
        .collect();
    let hierarchical = levels.first().is_some_and(|first| *first <= 2)
        && levels.windows(2).all(|pair| pair[1] <= pair[0] + 1)
        && levels.windows(2).any(|pair| pair[1] != pair[0]);
    levels.sort_unstable();
    levels.dedup();
    let words: usize = ctx
        .select("p")
        .iter()
        .map(|e| text(*e).split_whitespace().count())
        .sum();
    let lists = ctx.count("ul,ol,dl") > 0;
    let tables = ctx.count("table") > 0;
    for (test, yes, no) in [
        (
            ctx.count("main,article,[role=main]") > 0,
            "main content area",
            "main content area (<main>, <article>, or [role=\"main\"])",
        ),
        (
            hierarchical,
            "hierarchical headings",
            "hierarchical headings (h1 followed by h2, h3, etc.)",
        ),
        (
            words >= 30,
            "paragraph content",
            "paragraph content (at least 30 words of prose in <p> elements)",
        ),
        (
            lists || tables,
            "structured data (lists/tables)",
            "structured data (<ul>, <ol>, <dl>, or <table> elements)",
        ),
    ] {
        if test {
            present.push(yes)
        } else {
            missing.push(no)
        }
    }
    let n = present.len();
    let mut d = json!({"presentSignals":present,"missingSignals":missing,"signalCount":n,"headingLevels":levels,"paragraphWordCount":words,"hasLists":lists,"hasTables":tables});
    if n == 4 {
        pass(
            "geo-content-structure",
            "Page has excellent content structure for AI extraction (all 4 signals present)",
            d,
        )
    } else if n == 3 {
        warn(
            "geo-content-structure",
            format!(
                "Good content structure ({n}/4 signals). Missing: {}",
                missing.join("; ")
            ),
            d,
        )
    } else {
        d["recommendation"]=json!("Add a clear <main> or <article> area, use hierarchical headings, write paragraph prose, and include lists or tables for structured information");
        fail(
            "geo-content-structure",
            format!(
                "Poor content structure for AI extraction ({n}/4 signals). Missing: {}",
                missing.join("; ")
            ),
            d,
        )
    }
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
                "Applebot" | "Applebot-Extended" => ("Apple", group),
                "meta-externalagent" | "FacebookBot" => ("Meta", group),
                "DuckAssistBot" => ("DuckDuckGo", group),
                "MistralAI-User" => ("Mistral AI", "user-request"),
                "Amazonbot" => ("Amazon", group),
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
        "googleSearchAiControl":"Not measured. Googlebot controls crawl access for Search. The separate Search generative AI control is private to the site owner.",
        "note":"User-triggered fetches can follow separate policies. Robots access does not confirm indexing or citation."});
    if robots.is_none() {
        not_measured(
            ID,
            "Could not verify robots.txt for this URL",
            evidence,
            "could-not-verify",
        )
    } else if blocked == 0 {
        pass(ID, "Search crawlers are allowed for this URL", evidence)
    } else {
        let message = format!("{blocked} search crawler(s) blocked for this URL");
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
    let inspect = |address: &str| {
        let mut evidence = json!({"url":address,"state":"unavailable"});
        if let Ok(f) = ctx.fetch_url(address) {
            evidence["httpStatus"] = json!(f.status);
            evidence["finalUrl"] = json!(f.url.as_str());
            evidence["state"] = json!(match f.status {
                404 | 410 => "missing",
                200 if html(&f)
                    || f.headers
                        .get("content-type")
                        .is_some_and(|value| value.starts_with("application/xhtml+xml"))
                    || re(
                        r"(?i)^\s*(?:<!doctype\b|<(?:head|body|title|div|main|p|script|meta)[\s>])"
                    )
                    .is_match(f.html.trim_start_matches('\u{feff}')) =>
                    "html-fallback",
                200 if std::str::from_utf8(&f.bytes).is_ok_and(|body| {
                    body.trim_start_matches('\u{feff}')
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .and_then(|line| line.trim().strip_prefix('#'))
                        .is_some_and(|title| {
                            title.starts_with([' ', '\t']) && !title.trim().is_empty()
                        })
                }) =>
                    "valid",
                200 => "invalid-format",
                _ => "unavailable",
            });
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
    let message = match (state, links.is_empty(), broken) {
        ("valid", true, _) => "Valid /llms.txt found without a page reference",
        ("valid", false, true) => "Valid /llms.txt found with a broken page reference",
        ("valid", _, _) => "Valid /llms.txt found",
        ("html-fallback", _, _) => "/llms.txt returned an HTML fallback",
        (_, _, true) => "A page reference to llms.txt is broken",
        ("invalid-format", _, _) => "/llms.txt is missing a valid Markdown title",
        ("missing", _, _) => "No file found at /llms.txt",
        _ => "Could not verify /llms.txt",
    };
    let mut details = json!({"auditedUrl":ctx.url.as_str(),"direct":direct,"references":references,"referenceCount":links.len(),"checkedReferences":references.len(),"informational":true});
    let mut result = if state == "valid" && !broken {
        pass(ID, message, details)
    } else if state == "unavailable" && !broken {
        not_measured(ID, message, details, "could-not-verify")
    } else {
        details["recommendation"] = json!(
            "Serve a Markdown llms.txt with a project title and correct any broken references."
        );
        warn(ID, message, details)
    };
    result["advisory"] = json!(true);
    result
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
    use icu_normalizer::ComposingNormalizerBorrowed;
    use unicode_segmentation::UnicodeSegmentation;
    let normalized = ComposingNormalizerBorrowed::new_nfc().normalize(input);
    normalized.unicode_words().map(str::to_lowercase).collect()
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
    let scripts = json_scripts(doc);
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
    let body = visible_words(&doc.text_with_block_boundaries(&excluded));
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
    details["consistentFields"] = json!(consistent
        .iter()
        .map(|(field, _)| field)
        .collect::<Vec<_>>());
    details["driftFields"] = json!(drift
        .iter()
        .map(|(field, value)| json!({"field":field,"schemaValue":short(value,100)}))
        .collect::<Vec<_>>());
    if drift.is_empty() {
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
    let Some(robots) = &ctx.robots_txt else {
        return not_measured(
            "geo-content-signals",
            "robots.txt was not fetched, so Content-Signal cannot be checked",
            json!({"reason":"robotsTxtContent missing"}),
            "could-not-verify",
        );
    };
    let mut present = false;
    let mut pairs = json!({});
    let mut errors = vec![];
    for raw in robots.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if let Some(m) = re("(?i)^content-signal:\\s*(.*)$").captures(line) {
            present = true;
            let body = m[1].trim();
            if body.is_empty() {
                errors.push("empty Content-Signal".to_owned());
                continue;
            }
            for token in body.split(',').map(str::trim) {
                if let Some(kv) = re("(?i)^([a-z0-9-]+)\\s*=\\s*(yes|no)$").captures(token) {
                    let key = kv[1].to_lowercase();
                    if !["search", "ai-input", "ai-train"].contains(&key.as_str()) {
                        errors.push(format!("unknown key {key}"))
                    } else {
                        let value = kv[2].to_lowercase();
                        if pairs[&key].as_str().is_some_and(|old| old != value) {
                            errors.push(format!("conflicting values for {key}"));
                        }
                        pairs[&key] = json!(value)
                    }
                } else {
                    errors.push(if token.is_empty() {
                        "empty token".to_owned()
                    } else {
                        token.to_owned()
                    })
                }
            }
        }
    }
    let bots = [
        "GPTBot",
        "CCBot",
        "Google-Extended",
        "ClaudeBot",
        "Bytespider",
    ]
    .map(str::to_owned);
    let blocked = blocked(robots, &bots, &ctx.document_url());
    let contradiction = pairs["ai-train"] == "yes" && !blocked.is_empty();
    let mut d =
        json!({"present":present,"signals":pairs,"errors":errors,"blockedTrainingBots":blocked});
    if !present {
        pass(
            "geo-content-signals",
            "robots.txt has no Content-Signal directive",
            d,
        )
    } else if !errors.is_empty() || contradiction {
        let mut parts = errors;
        if contradiction {
            parts.push(format!(
                "ai-train=yes while {} {} disallowed",
                blocked.join(", "),
                if blocked.len() == 1 { "is" } else { "are" }
            ))
        }
        d["recommendation"]=json!("Use search, ai-input, and ai-train with yes or no. If training crawlers are disallowed, set ai-train=no.");
        warn(
            "geo-content-signals",
            format!("Content-Signal problem: {}", parts.join("; ")),
            d,
        )
    } else {
        pass(
            "geo-content-signals",
            "Content-Signal directive is consistent",
            d,
        )
    }
}
fn noai(ctx: &Context) -> Value {
    let mut directives = vec![];
    let mut values: Vec<_> = ctx
        .select("meta[name=robots i],meta[name=googlebot i]")
        .iter()
        .map(|e| e.value().attr("content").unwrap_or("").to_owned())
        .collect();
    values.push(ctx.header("x-robots-tag").unwrap_or("").to_owned());
    for v in values {
        for t in re("[,\\s]+").split(&v) {
            let t = t.trim().to_lowercase();
            if ["noai", "noimageai"].contains(&t.as_str()) && !directives.contains(&t) {
                directives.push(t)
            }
        }
    }
    pass(
        "geo-noai-signals",
        if directives.is_empty() {
            "No noai or noimageai directive".to_owned()
        } else {
            format!("AI opt-out declared: {}", directives.join(", "))
        },
        json!({"directives":directives}),
    )
}
fn license(ctx: &Context) -> Value {
    let Some(robots) = &ctx.robots_txt else {
        return not_measured(
            "geo-rsl-license",
            "robots.txt was not fetched, so a License directive cannot be checked",
            Value::Null,
            "could-not-verify",
        );
    };
    let mut urls = vec![];
    for raw in robots.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if let Some(m) = re("(?i)^license:\\s*(\\S+)").captures(line) {
            urls.push(
                ctx.resolve(&m[1])
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| m[1].to_owned()),
            )
        }
    }
    if urls.is_empty() {
        return pass(
            "geo-rsl-license",
            "robots.txt has no License directive",
            json!({"urls":[]}),
        );
    }
    let probes = urls
        .iter()
        .map(|url| (url, probe(ctx, "geo-rsl-license", url, false)))
        .collect::<Vec<_>>();
    let broken = probes
        .iter()
        .filter(|(_, response)| {
            !probe_unavailable(response.as_ref())
                && !response.as_ref().is_some_and(|f| {
                    f.status == 200
                        && !html(f)
                        && re("(?i)rsl|license|permits|prohibitions|usage").is_match(&f.html)
                })
        })
        .map(|(url, _)| url.as_str())
        .collect::<Vec<_>>();
    let unavailable = probes
        .iter()
        .filter(|(_, response)| probe_unavailable(response.as_ref()))
        .map(|(url, _)| url.as_str())
        .collect::<Vec<_>>();
    if broken.is_empty() && !unavailable.is_empty() {
        not_measured(
            "geo-rsl-license",
            "Could not verify the declared License target",
            json!({"urls":urls,"unavailable":unavailable}),
            "could-not-verify",
        )
    } else if broken.is_empty() {
        pass(
            "geo-rsl-license",
            "License target resolves",
            json!({"urls":urls}),
        )
    } else {
        warn(
            "geo-rsl-license",
            format!(
                "License target did not resolve as a license document: {}",
                broken.join(", ")
            ),
            json!({"urls":urls,"broken":broken,"recommendation":"Point License: at a document that returns 200 and describes the license, not an HTML page."}),
        )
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
