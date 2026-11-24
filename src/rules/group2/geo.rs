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
    f.status == 200
        && (f
            .headers
            .get("content-type")
            .is_some_and(|s| s.to_lowercase().contains("markdown"))
            || !html(f))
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
    out.push(if let Some((path,_))=probes.iter().find(|(_,f)|f.as_ref().is_some_and(|f|f.status==200&&!html(f))){pass("geo-agents-md",format!("AGENTS.md found at {path}"),json!({"path":path}))}else if let Some((path,_))=probes.iter().find(|(_,f)|f.as_ref().is_some_and(|f|f.status==200&&html(f))){warn("geo-agents-md",format!("{path} returned an HTML document instead of the instructions file"),json!({"path":path,"recommendation":"Serve AGENTS.md as text or Markdown, not the site HTML fallback."}))}else{warn("geo-agents-md","No AGENTS.md at the usual paths",json!({"paths":paths,"recommendation":"Add /AGENTS.md describing how an agent should use this site."}))});
    let manifests = [
        "/.well-known/mcp.json",
        "/.well-known/agent-card.json",
        "/.well-known/agent.json",
    ];
    let found: Vec<_> = manifests
        .iter()
        .filter(|p| {
            probe(ctx, "geo-well-known", &format!("{origin}{p}"), false)
                .is_some_and(|f| f.status == 200 && !html(&f))
        })
        .copied()
        .collect();
    out.push(if !found.is_empty(){pass("geo-well-known",format!("Agent manifest found: {}",found.join(", ")),json!({"found":found}))}else if probe(ctx,"geo-well-known",&format!("{origin}/.well-known/ai-plugin.json"),false).is_some_and(|f|f.status==200&&!html(&f)){warn("geo-well-known","Only a legacy ai-plugin.json manifest was found",json!({"found":["/.well-known/ai-plugin.json"],"recommendation":"Replace the ChatGPT plugin file with an MCP server card or an agent card."}))}else{warn("geo-well-known","No MCP or agent-card manifest under .well-known",json!({"found":[],"recommendation":"Publish /.well-known/mcp.json or /.well-known/agent-card.json if agents should call this site."}))});
    out.push(license(ctx));
    out.push(if probe(ctx,"geo-markdown-response",&format!("{origin}/"),true).is_some_and(|f|markdown(&f)){pass("geo-markdown-response","Root responds with Markdown",json!({"via":"accept"}))}else if probe(ctx,"geo-markdown-response",&format!("{origin}/index.md"),false).is_some_and(|f|f.status==200&&!html(&f)){pass("geo-markdown-response","index.md is available",json!({"via":"index.md"}))}else{warn("geo-markdown-response","The origin does not serve a Markdown representation of /",json!({"recommendation":"Answer Accept: text/markdown for /, or publish /index.md, so an agent can read the page without the HTML chrome."}))});
    let path = ctx.url.path();
    out.push(if path=="/"||path.is_empty(){pass("geo-markdown-page","The origin root is checked by the Markdown response rule",json!({"root":true}))}else if probe(ctx,"geo-markdown-page",ctx.url.as_str(),true).is_some_and(|f|markdown(&f)){pass("geo-markdown-page","This URL responds with Markdown",json!({"via":"accept"}))}else{let sibling=format!("{origin}{}.md",path.trim_end_matches('/'));if probe(ctx,"geo-markdown-page",&sibling,false).is_some_and(|f|markdown(&f)){pass("geo-markdown-page",format!("{sibling} is available"),json!({"via":"sibling"}))}else{warn("geo-markdown-page","This URL has no Markdown representation",json!({"recommendation":"Answer Accept: text/markdown for this URL, or publish the same path with a .md suffix."}))}});
    let terms = ["pay", "crawler-price", "x-crawler-price"]
        .iter()
        .any(|h| ctx.header(h).is_some_and(|s| !s.trim().is_empty()))
        || ctx
            .header("link")
            .is_some_and(|s| s.to_lowercase().contains("payment"));
    out.push(if ctx.status!=402{pass("geo-pay-per-crawl","The response is not a pay-per-crawl challenge",json!({"statusCode":ctx.status,"terms":terms}))}else if terms{pass("geo-pay-per-crawl","HTTP 402 includes payment terms",json!({"statusCode":402,"terms":true}))}else{warn("geo-pay-per-crawl","HTTP 402 does not say how a crawler can pay",json!({"statusCode":402,"terms":false,"recommendation":"Add a Pay or Crawler-Price header, or a Link with rel=payment, to the 402 response."}))});
    out
}
fn structure(ctx: &Context) -> Value {
    let mut present = vec![];
    let mut missing = vec![];
    let mut levels: Vec<_> = ctx
        .select("h1,h2,h3,h4,h5,h6")
        .iter()
        .filter_map(|e| e.value().name()[1..].parse::<u64>().ok())
        .collect();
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
            levels.len() >= 2 && levels[0] <= 2,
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
fn groups(robots: &str, split_blanks: bool) -> Vec<(Vec<String>, Vec<String>)> {
    let mut groups = vec![];
    let (mut agents, mut disallows) = (vec![], vec![]);
    for raw in robots.lines() {
        let line = if split_blanks {
            raw.trim()
        } else {
            raw.split('#').next().unwrap_or("").trim()
        };
        if line.is_empty() || line.starts_with('#') {
            if split_blanks && !agents.is_empty() {
                groups.push((agents, disallows));
                agents = vec![];
                disallows = vec![]
            }
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim().to_lowercase().as_str() {
            "user-agent" => {
                if !disallows.is_empty() {
                    groups.push((agents, disallows));
                    agents = vec![];
                    disallows = vec![]
                }
                agents.push(value.trim().to_lowercase());
            }
            "disallow" => disallows.push(value.trim().to_owned()),
            _ => {}
        }
    }
    if !agents.is_empty() {
        groups.push((agents, disallows))
    }
    groups
}
fn blocked(robots: &str, bots: &[String], split: bool) -> Vec<String> {
    let g = groups(robots, split);
    bots.iter()
        .filter(|bot| {
            g.iter().any(|(agents, paths)| {
                agents.iter().any(|a| a == "*" || a == &bot.to_lowercase())
                    && paths.iter().any(|s| s == "/")
            })
        })
        .cloned()
        .collect()
}
fn bots(ctx: &Context) -> Value {
    if !ctx.rule_enabled("geo-ai-bot-access") {
        return not_measured(
            "geo-ai-bot-access",
            "Rule is disabled",
            Value::Null,
            "not-applicable",
        );
    }
    let bots = constants("geo/ai-bot-access.ts", "AI_BOTS_BY_PURPOSE");
    let citation = strings(&bots["citation"]);
    let training = strings(&bots["training"]);
    let all = [citation.clone(), training].concat();
    let robots_url = format!("{}/robots.txt", ctx.url.origin().ascii_serialization());
    let robots = ctx
        .fetch_url(&robots_url)
        .ok()
        .filter(|p| p.status == 200)
        .map(|p| p.html);
    let Some(robots) = robots else {
        return pass(
            "geo-ai-bot-access",
            "No robots.txt found or not accessible - AI bots are not blocked",
            json!({"robotsTxtUrl":robots_url,"robotsTxtAccessible":false,"blockedBots":[],"totalBotsChecked":all.len()}),
        );
    };
    let blocked = blocked(&robots, &all, true);
    let allowed: Vec<_> = all
        .iter()
        .filter(|b| !blocked.contains(b))
        .cloned()
        .collect();
    let bc: Vec<_> = blocked
        .iter()
        .filter(|b| citation.contains(b))
        .cloned()
        .collect();
    let bt: Vec<_> = blocked
        .iter()
        .filter(|b| !citation.contains(b))
        .cloned()
        .collect();
    let mut d = json!({"robotsTxtUrl":robots_url,"robotsTxtAccessible":true,"blockedBots":blocked,"allowedBots":allowed,"blockedCitationBots":bc,"blockedTrainingBots":bt,"totalBotsChecked":all.len(),"citationBotsChecked":citation.len(),"blockedCount":blocked.len()});
    if blocked.is_empty() {
        pass(
            "geo-ai-bot-access",
            "AI bots are not blocked in robots.txt",
            d,
        )
    } else if bc.len() >= citation.len() {
        d["recommendation"]=json!("Allow the answer-engine crawlers (OAI-SearchBot, PerplexityBot, ClaudeBot, Google-Extended) to appear in AI answers. Training crawlers such as GPTBot can stay blocked if that is your policy.");
        fail("geo-ai-bot-access",format!("All {} AI answer engines are blocked in robots.txt - this site cannot be cited in AI-generated answers",citation.len()),d)
    } else if !bc.is_empty() {
        d["recommendation"]=json!("These crawlers fetch pages to answer user questions and can cite you. Blocking them removes this site from those answers.");
        warn(
            "geo-ai-bot-access",
            format!(
                "{} AI answer engine(s) blocked in robots.txt: {}",
                bc.len(),
                bc.join(", ")
            ),
            d,
        )
    } else {
        d["note"] =
            json!("Blocking training-only crawlers does not affect visibility in AI answers.");
        pass(
            "geo-ai-bot-access",
            format!(
                "Answer-engine crawlers are allowed; {} training-only crawler(s) blocked: {}",
                bt.len(),
                bt.join(", ")
            ),
            d,
        )
    }
}
fn llms(ctx: &Context) -> Value {
    let mut refs = vec![];
    if let Some(href) = ctx.attr("link[rel=llms]", "href").filter(|s| !s.is_empty()) {
        refs.push(format!("<link rel=\"llms\" href=\"{href}\">"))
    }
    if let Some(content) = ctx
        .attr("meta[name=llms]", "content")
        .filter(|s| !s.is_empty())
    {
        refs.push(format!("<meta name=\"llms\" content=\"{content}\">"))
    }
    for e in ctx.select("a[href]") {
        let href = e.value().attr("href").unwrap_or("");
        if let Some(path) = ["/llms.txt", "/.well-known/llms.txt"]
            .iter()
            .find(|p| href.ends_with(**p))
        {
            refs.push(format!("<a href=\"{href}\"> link to {path}"));
            break;
        }
    }
    for e in ctx.select("link[href]") {
        let href = e.value().attr("href").unwrap_or("");
        let rel = e.value().attr("rel").unwrap_or("");
        if rel == "llms" {
            continue;
        }
        if ["/llms.txt", "/.well-known/llms.txt"]
            .iter()
            .any(|p| href.ends_with(p))
        {
            refs.push(format!("<link rel=\"{rel}\" href=\"{href}\">"));
            break;
        }
    }
    let n = refs.len();
    let mut d = json!({"references":refs,"referenceCount":n,"note":"llms.txt is an emerging standard (llmstxt.org) - not yet required but recommended for AI visibility"});
    if n > 0 {
        pass(
            "geo-llms-txt",
            format!("llms.txt reference found ({n} reference(s))"),
            d,
        )
    } else {
        d["recommendation"]=json!("Add <link rel=\"llms\" href=\"/llms.txt\"> in <head>, or create /llms.txt describing your site for LLMs (see llmstxt.org)");
        warn(
            "geo-llms-txt",
            "No llms.txt reference found - consider adding for AI discoverability",
            d,
        )
    }
}
fn extract_string(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(s.to_owned())
    } else if let Some(a) = v.as_array() {
        a.first().and_then(extract_string)
    } else {
        v["name"]
            .as_str()
            .or(v["@value"].as_str())
            .map(str::to_owned)
    }
}
fn appears(target: &str, source: &str) -> bool {
    let t = normalize(target);
    if t.is_empty() || source.is_empty() {
        return false;
    }
    if source.contains(&t) || (length(&t) > 40 && source.contains(&truncate(&t, 40))) {
        return true;
    }
    let words: Vec<_> = t.split_whitespace().filter(|w| length(w) > 3).collect();
    !words.is_empty()
        && words.iter().filter(|w| source.contains(**w)).count() as f64 / words.len() as f64 >= 0.6
}
fn schema_drift(ctx: &Context) -> Value {
    let scripts = json_scripts(ctx);
    if scripts.is_empty() {
        return pass(
            "geo-schema-drift",
            "No JSON-LD structured data to check",
            json!({"jsonLdCount":0}),
        );
    }
    let mut schemas = vec![];
    for s in scripts.iter().flatten() {
        if let Some(g) = s["@graph"].as_array() {
            schemas.extend(g.iter().filter(|v| v.is_object()).cloned());
        } else if s.is_object() || s.is_array() {
            schemas.push(s.clone())
        }
    }
    if schemas.is_empty() {
        return pass(
            "geo-schema-drift",
            "No parseable JSON-LD structured data found",
            json!({"jsonLdCount":scripts.len(),"parsedSchemas":0}),
        );
    }
    let body = normalize(&visible(ctx, ""));
    let desc = ctx
        .attr("meta[name=description]", "content")
        .unwrap_or_default()
        .to_lowercase();
    let mut checks = vec![];
    for s in &schemas {
        for (field, value) in [
            (
                "name/headline",
                extract_string(&s["name"]).or(extract_string(&s["headline"])),
            ),
            ("description", extract_string(&s["description"])),
            ("author.name", extract_string(&s["author"])),
        ] {
            if let Some(v) = value.filter(|s| !s.is_empty()) {
                let found = appears(&v, &body) || (field == "description" && appears(&v, &desc));
                checks
                    .push(json!({"field":field,"schemaValue":truncate(&v,100),"foundOnPage":found}))
            }
        }
    }
    if checks.is_empty() {
        return pass(
            "geo-schema-drift",
            "JSON-LD found but no name, description, or author fields to verify",
            json!({"jsonLdCount":scripts.len(),"parsedSchemas":schemas.len(),"checksPerformed":0}),
        );
    }
    let drift: Vec<_> = checks
        .iter()
        .filter(|v| v["foundOnPage"] == false)
        .collect();
    let mut d = json!({"jsonLdCount":scripts.len(),"parsedSchemas":schemas.len(),"totalChecks":checks.len(),"consistentFields":checks.iter().filter(|v|v["foundOnPage"]==true).map(|v|v["field"].clone()).collect::<Vec<_>>(),"driftFields":drift.iter().map(|v|json!({"field":v["field"],"schemaValue":v["schemaValue"]})).collect::<Vec<_>>()});
    if drift.is_empty() {
        pass(
            "geo-schema-drift",
            format!(
                "Schema data is consistent with visible content ({} field(s) verified)",
                checks.len()
            ),
            d,
        )
    } else if drift.iter().any(|v| v["field"] == "name/headline") {
        d["recommendation"]=json!("Ensure the name or headline in your JSON-LD matches text that actually appears on the page");
        fail(
            "geo-schema-drift",
            "Schema name/headline not found in visible page content",
            d,
        )
    } else {
        d["recommendation"]=json!("Keep JSON-LD structured data consistent with visible page content to avoid misleading AI systems");
        warn(
            "geo-schema-drift",
            format!(
                "{} schema field(s) don't match visible content: {}",
                drift.len(),
                drift
                    .iter()
                    .map(|v| v["field"].as_str().unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            d,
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
                        pairs[&key] = json!(kv[2].to_lowercase())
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
    let blocked = blocked(robots, &bots, false);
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
    let broken: Vec<_> = urls
        .iter()
        .filter(|u| {
            !probe(ctx, "geo-rsl-license", u, false).is_some_and(|f| {
                f.status == 200
                    && !html(&f)
                    && re("(?i)rsl|license|permits|prohibitions|usage").is_match(&f.html)
            })
        })
        .cloned()
        .collect();
    if broken.is_empty() {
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
