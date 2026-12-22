use super::*;

fn repeated_urls(chain: &[Value]) -> Vec<&str> {
    let mut seen = Vec::new();
    let mut duplicates = Vec::new();
    for hop in chain {
        let url = hop["url"].as_str().unwrap_or("");
        let normalized = Url::parse(url)
            .map(|url| url.to_string())
            .unwrap_or_else(|_| url.to_owned());
        if seen.contains(&normalized) {
            duplicates.push(url);
        }
        seen.push(normalized);
    }
    duplicates
}

pub(crate) fn redirect_loop_result(chain: &[Value]) -> Value {
    let id = "redirect-loop";
    let duplicates = repeated_urls(chain);
    if duplicates.is_empty() {
        pass(
            id,
            "No redirect loop detected",
            json!({"chainLength":chain.len()}),
        )
    } else {
        fail(
            id,
            format!(
                "Redirect loop detected: {} URL(s) appear more than once in the chain",
                duplicates.len()
            ),
            json!({"chainLength":chain.len(),"duplicateUrls":duplicates,"chain":chain}),
        )
    }
}

fn case_normalization(c: &Context, current: &str) -> Value {
    const ID: &str = "redirect-case-normalization";
    let Some(href) = canonical(c) else {
        let message = if !c.has("link[rel=canonical]") {
            "No canonical URL to compare"
        } else {
            "Canonical tag has no href value"
        };
        return pass(ID, message, Value::Null);
    };
    let Some((url, canonical)) = Url::parse(current).ok().and_then(|url| {
        let canonical = url.join(&href).ok()?;
        Some((url, canonical))
    }) else {
        return pass(ID, "Could not parse URLs for comparison", Value::Null);
    };
    let mut details = json!({"url":url.as_str(),"canonical":canonical.as_str()});
    if url == canonical {
        return pass(ID, "Current URL matches canonical URL", details);
    }

    use url::Position::{AfterPath, BeforePath};
    let normalize_escapes = |path: &str| {
        re(r"%[[:xdigit:]]{2}")
            .replace_all(path, |escape: &regex::Captures<'_>| {
                escape[0].to_ascii_uppercase()
            })
            .into_owned()
    };
    let path = normalize_escapes(url.path());
    let canonical_path = normalize_escapes(canonical.path());
    if url[..BeforePath] == canonical[..BeforePath] && url[AfterPath..] == canonical[AfterPath..] {
        if path == canonical_path {
            return pass(
                ID,
                "Current URL and canonical use equivalent percent-escape spelling",
                details,
            );
        }
        if path.eq_ignore_ascii_case(&canonical_path) {
            details["recommendation"] = json!(
                "Configure the server to redirect non-canonical URL casings to the canonical form"
            );
            return warn(
                ID,
                "Canonical URL differs from current URL only by letter casing; add a case-normalization redirect",
                details,
            );
        }
    }
    pass(
        ID,
        "URL and canonical differ by more than case (handled by other rules)",
        details,
    )
}

fn refresh_navigation<'a>(c: &Context, content: &'a str) -> Option<(u64, Option<&'a str>)> {
    // HTML's same declarative refresh steps apply to the header and to meta.
    let trim = |ch| matches!(ch, '\t' | '\n' | '\x0c' | '\r' | ' ');
    let input = content.trim_start_matches(trim);
    let digits = input.bytes().take_while(u8::is_ascii_digit).count();
    let delay = if digits == 0 {
        input.starts_with('.').then_some(0)?
    } else {
        input[..digits].parse::<u64>().ok()?
    };
    let rest = input[digits..].trim_start_matches(|ch: char| ch == '.' || ch.is_ascii_digit());
    if !rest.is_empty() && !rest.starts_with(|ch| trim(ch) || matches!(ch, ';' | ',')) {
        return None;
    }
    let target = rest.trim_start_matches(trim);
    let target = target
        .strip_prefix([';', ','])
        .unwrap_or(target)
        .trim_start_matches(trim);
    let target = re(r"(?i)^url[\t\n\x0c\r ]*=[\t\n\x0c\r ]*")
        .find(target)
        .map_or(target, |prefix| &target[prefix.end()..]);
    let target = if let Some(quote) = target.chars().next().filter(|ch| matches!(ch, '\'' | '"')) {
        target[1..].split(quote).next().unwrap_or("")
    } else {
        target.trim_end_matches(trim)
    };
    if target.is_empty() {
        Some((delay, None))
    } else {
        c.document_url()
            .join(target)
            .ok()
            .filter(|url| url.scheme() != "javascript")
            .map(|_| (delay, Some(target)))
    }
}

fn navigation_chain(c: &Context) -> Value {
    const ID: &str = "redirect-navigation-chain";
    let chain = &c.redirect_chain;
    let incomplete = || {
        not_measured(
            ID,
            "The redirect destination could not be verified",
            json!({"state":"incomplete","chain":chain}),
            "could-not-verify",
        )
    };
    let Some((last, redirects)) = chain.split_last() else {
        return incomplete();
    };
    if !redirects.is_empty() && !repeated_urls(chain).is_empty() {
        return not_measured(
            ID,
            "A loop prevents a direct destination recommendation",
            json!({"state":"loop"}),
            "not-applicable",
        );
    }
    let Some(destination) = last["url"].as_str() else {
        return incomplete();
    };
    if last["statusCode"] != c.status || !(200..300).contains(&c.status) {
        if !redirects.is_empty() && last["statusCode"] == c.status && c.status >= 400 {
            return not_measured(
                ID,
                "The redirect target returned an error",
                json!({"state":"broken","finalStatusCode":c.status}),
                "not-applicable",
            );
        }
        return incomplete();
    }
    // Only recommend a shortcut when each Location leads to the next recorded response.
    for pair in chain.windows(2) {
        let hop = &pair[0];
        let target = hop["url"]
            .as_str()
            .and_then(|url| Url::parse(url).ok())
            .and_then(|url| url.join(hop["location"].as_str()?).ok());
        let Some(mut target) = target else {
            return incomplete();
        };
        target.set_fragment(None);
        if !matches!(
            hop["statusCode"].as_u64(),
            Some(301 | 302 | 303 | 307 | 308)
        ) || pair[1]["url"] != target.as_str()
        {
            return incomplete();
        }
    }
    let count = redirects.len();
    if count < 2 {
        return pass(
            ID,
            "No multi-hop page redirect",
            json!({"redirectCount":count}),
        );
    }
    let Some(source) = chain[0]["url"].as_str() else {
        return incomplete();
    };
    warn(
        ID,
        format!("The requested page takes {count} redirects to reach {destination}"),
        json!({"state":"chain", "sourceUrl":source, "redirectCount":count, "chain":chain,
            "finalUrl":destination,"finalStatusCode":c.status,
            "recommendation":format!("Redirect {source} directly to {destination} and update the sitemap and internal links.")}),
    )
}

pub(super) fn redirects(c: &Context, o: &mut Vec<Value>) {
    let n = c.redirect_chain.len();
    for id in ["redirect-type", "redirect-loop", "redirect-broken"] {
        if n == 0 {
            o.push(not_measured(
                id,
                "Redirect chain was not recorded for this page",
                Value::Null,
                "could-not-verify",
            ));
            continue;
        }
        let r = match id {
            "redirect-type" => {
                let hops: Vec<_> = c
                    .redirect_chain
                    .iter()
                    .filter(|v| {
                        matches!(v["statusCode"].as_u64(), Some(301 | 302 | 303 | 307 | 308))
                    })
                    .collect();
                let codes: Vec<_> = hops
                    .iter()
                    .filter_map(|v| v["statusCode"].as_u64())
                    .collect();
                let temporary: Vec<_> = hops
                    .iter()
                    .filter(|v| matches!(v["statusCode"].as_u64(), Some(302 | 303 | 307)))
                    .map(|v| json!({"url":v["url"],"statusCode":v["statusCode"]}))
                    .collect();
                if hops.is_empty() {
                    pass(id, "Page is not a redirect", json!({"statusCode":c.status}))
                } else if temporary.is_empty() {
                    pass(
                        id,
                        format!(
                            "Permanent redirect ({}) correctly used",
                            codes
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(" → ")
                        ),
                        json!({"statusCodes":codes,"type":"permanent"}),
                    )
                } else {
                    warn(
                        id,
                        format!(
                            "Temporary redirect ({}) detected; use 301 or 308 for permanent moves to preserve link equity",
                            temporary
                                .iter()
                                .map(|v| v["statusCode"].to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        json!({"statusCodes":codes,"type":"temporary","temporaryHops":temporary,"recommendation":"Change to 301 (Moved Permanently) or 308 (Permanent Redirect) if the move is permanent"}),
                    )
                }
            }
            "redirect-loop" => redirect_loop_result(&c.redirect_chain),
            _ => {
                if n < 2 {
                    pass(
                        id,
                        "Page did not redirect",
                        json!({"finalStatusCode":c.status,"chainLength":n}),
                    )
                } else if c.status >= 400 {
                    let et = if c.status < 500 {
                        "client error"
                    } else {
                        "server error"
                    };
                    fail(
                        id,
                        format!(
                            "Redirect chain ends in {} ({et}); the redirect destination is broken",
                            c.status
                        ),
                        json!({"finalStatusCode":c.status,"errorType":et,"chainLength":n,"chain":c.redirect_chain}),
                    )
                } else {
                    pass(
                        id,
                        "Redirect chain resolves to a valid page",
                        json!({"finalStatusCode":c.status,"chainLength":n}),
                    )
                }
            }
        };
        let mut r = r;
        if n > 1 && id == "redirect-type" {
            r["details"]["chain"] = json!(c.redirect_chain);
        }
        o.push(r);
    }
    if c.rule_enabled("redirect-navigation-chain") {
        o.push(navigation_chain(c));
    }
    let current = c
        .redirect_chain
        .last()
        .and_then(|v| v["url"].as_str())
        .unwrap_or(c.url.as_str());
    o.push(case_normalization(c, current));
    for id in ["redirect-meta-refresh", "redirect-http-refresh"] {
        let content = if id.ends_with("meta-refresh") {
            c.attr("meta[http-equiv=refresh i]", "content")
        } else {
            c.header("refresh").map(str::to_string)
        };
        let exists = if id.ends_with("meta-refresh") {
            c.has("meta[http-equiv=refresh i]")
        } else {
            content.as_ref().is_some_and(|c| !c.is_empty())
        };
        if !exists {
            o.push(pass(
                id,
                if id.ends_with("meta-refresh") {
                    "No meta refresh redirect found"
                } else {
                    "No Refresh HTTP header present"
                },
                Value::Null,
            ));
            continue;
        }
        let content = content.unwrap_or_default();
        let is_http = id.ends_with("http-refresh");
        let Some((delay, target)) = refresh_navigation(c, &content) else {
            o.push(pass(
                id,
                if is_http {
                    "Malformed HTTP Refresh does not declare valid navigation"
                } else {
                    "Malformed meta refresh does not declare valid navigation"
                },
                if is_http {
                    json!({"refreshHeader":content})
                } else {
                    json!({"content":content})
                },
            ));
            continue;
        };
        let mut d = json!({"delay":delay});
        d[if is_http { "refreshHeader" } else { "content" }] = json!(content);
        if let Some(t) = target {
            d["targetUrl"] = json!(t);
        }
        o.push(if is_http{fail(id,"Refresh HTTP header detected; use proper 301/302 status codes for redirects",d)}else if delay==0{fail(id,"Meta refresh with delay 0 detected; use a server-side 301 redirect instead",d)}else{warn(id,format!("Meta refresh with {delay}s delay detected; search engines may not follow this redirect"),d)});
    }
    let scripts: Vec<_> = c
        .select("script:not([src])")
        .iter()
        .map(|e| e.text().collect::<String>())
        .filter(|s| !s.trim().is_empty())
        .collect();
    let patterns = [
        r"window\.location(?:\s*\.\s*href)?\s*=[^=]",
        r"\blocation\.href\s*=[^=]",
        r"location\.replace\s*\(",
        r"location\.assign\s*\(",
        r"document\.location(?:\s*\.\s*href)?\s*=[^=]",
    ];
    let matched = unique(
        scripts
            .iter()
            .flat_map(|s| {
                patterns
                    .iter()
                    .filter(|p| re(p).is_match(s))
                    .map(|s| s.to_string())
            })
            .collect(),
    );
    o.push(if scripts.is_empty() {
        pass(
            "redirect-javascript",
            "No inline scripts found",
            Value::Null,
        )
    } else if matched.is_empty() {
        pass(
            "redirect-javascript",
            "No JavaScript redirects detected in inline scripts",
            Value::Null,
        )
    } else {
        warn(
            "redirect-javascript",
            format!(
                "JavaScript redirect detected ({} pattern(s) found); search engines may not follow",
                matched.len()
            ),
            json!({"matchedPatterns":matched,"inlineScriptCount":scripts.len()}),
        )
    });
    const RESOURCE: &str = "redirect-resource";
    let document = c.document_url();
    if document.scheme() != "https" {
        o.push(pass(
            RESOURCE,
            "Page is not HTTPS; resource redirect check not applicable",
            Value::Null,
        ));
    } else {
        let mut resources = Vec::new();
        let mut counts = serde_json::Map::new();
        for (selector, attr, kind) in [
            ("link[rel~=stylesheet i][href]", "href", "stylesheet"),
            ("script[src]", "src", "script"),
            ("img[src]", "src", "image"),
        ] {
            for element in c.select(selector) {
                if let Some(url) = element
                    .value()
                    .attr(attr)
                    .map(str::trim)
                    .filter(|value| Url::parse(value).is_ok_and(|url| url.scheme() == "http"))
                {
                    resources.push(json!({"type":kind,"url":url}));
                    let count = counts.entry(kind).or_insert(json!(0));
                    *count = json!(count.as_u64().unwrap_or_default() + 1);
                }
            }
        }
        o.push(if resources.is_empty() {
            pass(RESOURCE, "No HTTP resources found on HTTPS page", Value::Null)
        } else {
            warn(RESOURCE, format!("Found {} HTTP resource reference(s) on an HTTPS page", resources.len()), json!({
                "totalHttpResources":resources.len(),"byType":counts,"resources":resources.iter().take(20).collect::<Vec<_>>(),
                "recommendation":"Use HTTPS resource URLs so visitors do not depend on browser upgrades or blocked mixed content."
            }))
        });
    }
    for id in [
        "redirect-resource-broken",
        "redirect-resource-chain",
        "redirect-resource-loop",
    ] {
        let Some(assets) = c.assets.as_ref() else {
            o.push(not_measured(
                id,
                "Rendered page assets not captured - run with --cwv to measure resource redirects",
                Value::Null,
                if c.rendered_html.is_some() {
                    "could-not-verify"
                } else {
                    "needs-render"
                },
            ));
            continue;
        };
        let chain_len = |a: &Value| a["redirectChain"].as_array().map(Vec::len).unwrap_or(0);
        let terminal_success =
            |asset: &Value| matches!(asset["statusCode"].as_u64(), Some(200..=299 | 304));
        let bad: Vec<_> = assets
            .iter()
            .filter(|a| match id {
                "redirect-resource-broken" => {
                    chain_len(a) > 0 && a["statusCode"].as_u64().unwrap_or(0) >= 400
                }
                "redirect-resource-chain" => {
                    a["redirectLoop"] != true && terminal_success(a) && chain_len(a) >= 2
                }
                _ => a["redirectLoop"] == true,
            })
            .collect();
        let mut d = json!({"assetsChecked":assets.len()});
        if id.ends_with("broken") {
            d["redirectedCount"] = json!(assets.iter().filter(|a| chain_len(a) > 0).count());
        }
        if id.ends_with("chain") {
            d["singleHopRedirects"] = json!(
                assets
                    .iter()
                    .filter(|a| terminal_success(a) && chain_len(a) == 1)
                    .count()
            );
        }
        if bad.is_empty() {
            if let Some(count) = c
                .render_diagnostics
                .as_ref()
                .and_then(|diagnostics| diagnostics["blockedRequestCount"].as_u64())
                .filter(|&count| count > 0)
            {
                d["blockedRequestCount"] = json!(count);
                o.push(not_measured(
                    id,
                    "No resource redirect defect was observed among resources allowed by the rendering profile",
                    d,
                    "could-not-verify",
                ));
                continue;
            }
            o.push(pass(
                id,
                match id {
                    "redirect-resource-broken" => {
                        "No redirected resources resolve to a broken (4xx/5xx) response"
                    }
                    "redirect-resource-chain" => "No multi-hop resource redirect chains detected",
                    _ => "No resource redirect loops detected",
                },
                d,
            ));
            continue;
        }
        d[match id {
            "redirect-resource-broken" => "brokenCount",
            "redirect-resource-chain" => "chainedCount",
            _ => "loopCount",
        }] = json!(bad.len());
        if id.ends_with("broken") {
            d.as_object_mut().unwrap().remove("redirectedCount");
        }
        d["resources"]=json!(bad.iter().take(20).map(|a|{let mut r=json!({"url":a["url"],"resourceType":a["resourceType"],"chainLength":chain_len(a)});if !id.ends_with("loop"){r["finalStatusCode"]=a["statusCode"].clone();}r}).collect::<Vec<_>>());
        d["recommendation"] = json!(match id {
            "redirect-resource-broken" =>
                "Update the resource URLs to point directly at a working destination",
            "redirect-resource-chain" =>
                "Update the resource URLs to point directly at the final destination",
            _ =>
                "Fix the redirect target so the chain resolves to a final resource instead of looping",
        });
        let n = bad.len();
        o.push(if id.ends_with("chain"){warn(id,format!("{n} page resource(s) resolve through redirect chains of 2 or more hops"),d)}else{fail(id,if id.ends_with("broken"){format!("{n} redirected resource(s) resolve to a 4xx/5xx status; the redirect destination is broken")}else{format!("{n} page resource(s) are caught in a redirect loop and never resolve")},d)});
    }
}
