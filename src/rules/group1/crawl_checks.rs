use super::*;

fn pagination_info(u: &Url) -> Option<(u64, String)> {
    for p in ["page", "p", "pg", "offset", "start", "paged"] {
        if let Some((_, v)) = u.query_pairs().find(|(k, _)| k == p)
            && let Some(n) = re(r"^\d+")
                .find(&v)
                .and_then(|m| m.as_str().parse::<u64>().ok())
                .filter(|n| *n > 0)
        {
            return Some((n, p.into()));
        }
    }
    re(r"/page/(\d+)/?$|/(\d+)/?$")
        .captures(u.path())
        .and_then(|m| m.get(1).or_else(|| m.get(2)))
        .and_then(|m| m.as_str().parse::<u64>().ok())
        .filter(|n| *n > 1)
        .map(|n| (n, "path".into()))
}
fn pagination_label(c: &Context) -> Option<String> {
    let document = c.document_url();
    for p in ["page", "p", "pg", "offset", "start", "paged"] {
        if re(&format!(r"(?i)[?&]{p}=\d+")).is_match(document.as_str()) {
            return Some(format!("?{p}=N"));
        }
    }
    if re(r"(?i)/page/\d+/?$").is_match(document.as_str()) {
        return Some("/page/N".into());
    }
    None
}
fn ni_sources(c: &Context) -> Vec<String> {
    let restricts_indexing = |tokens: Vec<String>| {
        tokens
            .iter()
            .any(|directive| matches!(directive.as_str(), "noindex" | "none"))
    };
    let mut s = Vec::new();
    for bot in ["robots", "googlebot"] {
        if c.select(&format!("meta[name={bot} i]")).iter().any(|meta| {
            meta.value()
                .attr("content")
                .map(crate::engine::robots_directive_tokens)
                .is_some_and(restricts_indexing)
        }) {
            s.push(format!("meta[name=\"{bot}\"]"));
        }
    }
    if c.header("x-robots-tag")
        .map(crate::engine::google_header_directives)
        .is_some_and(restricts_indexing)
    {
        s.push("X-Robots-Tag header".into());
    }
    s
}
fn pagination_url(base: &Url, href: &str) -> Option<Url> {
    if href.trim().is_empty() || href.trim_start().starts_with('#') {
        return None;
    }
    base.join(href)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
}

fn pager_evidence(c: &Context) -> Vec<Value> {
    let base = c.original_document_base();
    let document = c.document_url();
    let mut targets = Vec::new();
    for link in c.select("head link[rel][href]") {
        let Some(target) = pagination_url(&base, link.attr("href").unwrap()) else {
            continue;
        };
        if same_resource(target.as_str(), document.as_str()) {
            continue;
        }
        for rel in link
            .attr("rel")
            .unwrap()
            .split_ascii_whitespace()
            .filter(|rel| rel.eq_ignore_ascii_case("next") || rel.eq_ignore_ascii_case("prev"))
        {
            targets.push(json!({"rel":rel,"destination":target,"state":"missing"}));
        }
    }
    if targets.is_empty() {
        return targets;
    }
    let mut pending = std::collections::HashMap::<String, Vec<usize>>::new();
    for (index, item) in targets.iter().enumerate() {
        pending
            .entry(resource_key(item["destination"].as_str().unwrap()))
            .or_default()
            .push(index);
    }
    let mut controls = 0;
    for anchor in c.select("body a, body button") {
        let Some(href) = anchor.attr("href").filter(|h| !h.trim().is_empty()) else {
            controls += 1;
            continue;
        };
        if anchor.value().name() == "a"
            && let Ok(url) = base.join(href)
            && let Some(indices) = pending.remove(&resource_key(url.as_str()))
        {
            for i in indices {
                targets[i]["state"] = json!("anchor");
                targets[i]["href"] = json!(href);
            }
        }
    }
    let rendered = !pending.is_empty()
        && c.visit_rendered_anchors(|url, element| {
            if let Some(indices) = pending.remove(&resource_key(url.as_str())) {
                for i in indices {
                    targets[i]["state"] = json!("rendered-only");
                    targets[i]["href"] = json!(element.attr("href"));
                }
            }
            Ok(())
        })
        .unwrap_or(false);
    for item in &mut targets {
        item["pageControlsWithoutHref"] = json!(controls);
        if !rendered && item["state"] == "missing" {
            item["renderLimit"] = json!("Rendered anchors could not be verified");
        }
    }
    targets
}

#[test]
fn pagination_distinguishes_rendered_and_unavailable_links() {
    let mut c = Context::from_html(
        "https://example.test/page",
        "<link rel=next href='?p=2'><body><a onclick='next()'>Next</a>",
    );
    let item = &pager_evidence(&c)[0];
    assert_eq!(item["state"], "missing");
    assert!(item["renderLimit"].is_string());
    c.rendered_html = Some("<a href='?p=2'>Next</a>".into());
    c.render_diagnostics = Some(json!({"documentUrl":"https://example.test/page"}));
    assert_eq!(pager_evidence(&c)[0]["state"], "rendered-only");
}

#[test]
fn pager_preserves_queries_and_document_base() {
    let c = Context::from_html(
        "https://example.test/",
        "<base href='/blog/'><link rel=next href='?page=2'><link rel=prev href='?page=1'><body><a href='/blog/?page=2#top'>Next</a><button>Previous</button>",
    );
    let rows = pager_evidence(&c);
    assert_eq!(rows[0]["state"], "anchor");
    assert_eq!(rows[1]["state"], "missing");
    assert_eq!(rows[1]["pageControlsWithoutHref"], 1);
}

#[test]
fn pagination_detects_loops_at_the_final_response_url() {
    let mut c = Context::from_html("https://example.test/old", "<link rel=next href='?page=2'>");
    c.redirect_chain = vec![json!({"url":"https://example.test/blog/?page=2","status":200})];
    let mut checks = Vec::new();
    pagination(&c, &mut checks);
    assert!(pager_evidence(&c).is_empty());
    assert!(
        checks
            .iter()
            .any(|check| check["ruleId"] == "crawl-pagination-loop" && check["status"] == "fail"),
        "{checks:?}"
    );
}

fn pagination(c: &Context, o: &mut Vec<Value>) {
    let next = c.attr("link[rel~=next i]", "href");
    let prev = c.attr("link[rel~=prev i]", "href");
    let has = next.is_some() || prev.is_some();
    let document = c.document_url();
    let url = document.as_str();
    let base = c.original_document_base();
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    let mut loops = Vec::new();
    for (rel, href) in [("next", &next), ("prev", &prev)] {
        if let Some(h) = href {
            if let Some(u) = pagination_url(&base, h) {
                valid.push(json!({"rel":rel,"href":h,"resolved":u.as_str()}));
                if same_resource(u.as_str(), url) {
                    loops.push(json!({"rel":rel,"href":h}));
                }
            } else {
                invalid.push(json!({"rel":rel,"href":h,"error":format!("Invalid URL: \"{h}\"")}));
            }
        }
    }
    o.push(if !has {
        pass(
            "crawl-pagination-broken",
            "No pagination links found (rel=\"next\"/\"prev\")",
            json!({"hasPagination":false}),
        )
    } else {
        let mut d = json!({"nextHref":next,"prevHref":prev,"validLinks":valid,"issues":invalid});
        if invalid.is_empty() {
            let rels = valid
                .iter()
                .map(|d| format!("rel=\"{}\"", d["rel"].as_str().unwrap()))
                .collect::<Vec<_>>()
                .join(" and ");
            pass(
                "crawl-pagination-broken",
                format!("Pagination {rels} link(s) have valid URLs"),
                d,
            )
        } else {
            let rels = invalid
                .iter()
                .map(|d| format!("rel=\"{}\"", d["rel"].as_str().unwrap()))
                .collect::<Vec<_>>()
                .join(" and ");
            d["impact"] = json!("Search engines cannot follow broken pagination links");
            d["recommendation"] =
                json!("Fix the pagination link URLs to use valid, absolute or relative URLs");
            fail(
                "crawl-pagination-broken",
                format!("Pagination {rels} link(s) have invalid URLs"),
                d,
            )
        }
    });
    o.push(if !has{pass("crawl-pagination-loop","No pagination links found (rel=\"next\"/\"prev\")",json!({"hasPagination":false}))}else{let mut d=json!({"currentUrl":url,"nextHref":next,"prevHref":prev,"loops":loops});if loops.is_empty(){pass("crawl-pagination-loop","Pagination links do not create a loop",d)}else{let rels=loops.iter().map(|d|format!("rel=\"{}\"",d["rel"].as_str().unwrap())).collect::<Vec<_>>().join(" and ");d["impact"]=json!("Pagination loops waste crawl budget and prevent proper indexing of paginated series");d["recommendation"]=json!("Fix pagination links to point to the correct next/previous page in the series");fail("crawl-pagination-loop",format!("Pagination {rels} points back to the current page (infinite loop)"),d)}});
    o.push(pagination_sequence(c, &next, &prev));
    let sources = ni_sources(c);
    o.push(if !has{pass("crawl-pagination-noindex","Page is not paginated (no rel=\"next\"/\"prev\" links)",json!({"isPaginated":false}))}else{let mut d=json!({"isPaginated":true,"hasNext":next.is_some(),"hasPrev":prev.is_some(),"isNoindexed":!sources.is_empty(),"noindexSources":sources});if sources.is_empty(){pass("crawl-pagination-noindex","Paginated page is not noindexed (correct)",d)}else{d["impact"]=json!("Noindexing paginated pages prevents content discovery and can break pagination series");d["recommendation"]=json!("Remove noindex from paginated pages; use rel=\"canonical\" to consolidate signals instead");warn("crawl-pagination-noindex",format!("Paginated page has noindex directive (via {})",sources.join(", ")),d)}});
    let label = pagination_label(c);
    o.push(if has {
        let evidence = pager_evidence(c);
        let missing = evidence.iter().filter(|item| item["state"]!="anchor").count();
        let details=json!({"hasNext":next.is_some(),"hasPrev":prev.is_some(),"nextHref":next,"prevHref":prev,"source":url,"anchors":evidence});
        let message = if missing>0 {
            format!("{missing} declared pagination destination(s) lack an ordinary anchor in the source HTML. Check rendered links and use an anchor with href.")
        } else {
            "Pagination relations recorded. Only valid non-loop destinations are checked for matching anchors.".to_owned()
        };
        if missing > 0 { warn("crawl-pagination-orphaned",message,details) } else { pass("crawl-pagination-orphaned",message,details) }
    }else if c.html.trim().is_empty(){not_measured("crawl-pagination-orphaned","Source HTML unavailable",Value::Null,"could-not-verify")
    }else if let Some(label)=&label{warn("crawl-pagination-orphaned",format!("URL appears paginated ({label}) but is missing rel=\"next\"/\"prev\" link tags"),json!({"url":url,"matchedPattern":label,"hasPaginationLinks":false,"impact":"Search engines may not understand the pagination series without rel=\"next\"/\"prev\"","recommendation":"Add <link rel=\"next\"> and/or <link rel=\"prev\"> to declare the pagination relationship"}))}else{pass("crawl-pagination-orphaned","Page does not appear to be paginated",json!({"isPaginated":false,"hasPaginationLinks":false}))});
    let pi = pagination_info(&document);
    let can = preferred_canonical(c).map(|(base, href)| declared_canonical_target(&base, &href));
    o.push(if pi.is_none()&&!has{pass("crawl-pagination-canonical","Page does not appear to be paginated",json!({"isPaginated":false,"hasPaginationLinks":false}))}else{let mut d=json!({"isPaginated":pi.is_some(),"hasPrevLink":prev.is_some(),"hasNextLink":next.is_some(),"canonical":can,"currentUrl":url});if let Some((n,p))=&pi{d["pageNumber"]=json!(n);d["paginationMethod"]=json!(p);}
if let Some(can)=&can{if same_resource(can,url){pass("crawl-pagination-canonical","Paginated page has self-referencing canonical (correct)",d)}else{let cp=Url::parse(can).ok().and_then(|u|pagination_info(&u));if pi.as_ref().is_some_and(|p|p.0>1)&&cp.as_ref().is_none_or(|p|p.0==1){d["issue"]=json!("Page 2 and later canonicalize to page 1, so search engines may drop them and miss the items they list");d["recommendation"]=json!("Each paginated page should have a self-referencing canonical");fail("crawl-pagination-canonical",format!("Paginated page {} canonicalizes to page 1 (incorrect)",pi.as_ref().unwrap().0),d)}else{d["recommendation"]=json!("Verify this is intentional; typically each paginated page should self-reference");warn("crawl-pagination-canonical","Paginated page canonical does not match current URL",d)}}}else{d["recommendation"]=json!("Add a self-referencing canonical tag to this paginated page");warn("crawl-pagination-canonical","Paginated page is missing canonical tag",d)}});
}

pub(super) fn crawl(c: &Context, o: &mut Vec<Value>) {
    pagination(c, o);
    crawl_robots(c, o);
    let links = crawl_links(c);
    crawl_sitemap(c, &links, o);
    crawl_cross(c, &links, o);
    crawl_misc(c, o);
}
fn pagination_sequence(c: &Context, next: &Option<String>, prev: &Option<String>) -> Value {
    let id = "crawl-pagination-sequence";
    match (next, prev) {
        (Some(next), Some(prev)) => {
            let base = c.original_document_base();
            let n = pagination_url(&base, next);
            let p = pagination_url(&base, prev);
            match (n, p) {
                (Some(n), Some(p)) => {
                    let mut d = json!({"currentUrl":c.document_url().as_str(),"nextHref":next,"prevHref":prev,"resolvedNext":n.as_str(),"resolvedPrev":p.as_str()});
                    if same_resource(n.as_str(), p.as_str()) {
                        d["impact"] =
                            json!("Search engines cannot determine the correct page ordering");
                        d["recommendation"] = json!(
                            "Ensure rel=\"next\" and rel=\"prev\" point to different pages in the series"
                        );
                        fail(
                            id,
                            "Pagination next and prev links point to the same URL (broken sequence)",
                            d,
                        )
                    } else {
                        pass(
                            id,
                            "Pagination next and prev links point to different pages (correct sequence)",
                            d,
                        )
                    }
                }
                (None, _) => pass(
                    id,
                    "Cannot validate sequence: next link URL is invalid",
                    json!({"nextHref":next,"prevHref":prev}),
                ),
                (_, None) => pass(
                    id,
                    "Cannot validate sequence: prev link URL is invalid",
                    json!({"nextHref":next,"prevHref":prev}),
                ),
            }
        }
        _ => pass(
            id,
            if next.is_some() || prev.is_some() {
                "Only one pagination direction present (sequence check not applicable)"
            } else {
                "No pagination links found"
            },
            json!({"hasNext":next.is_some(),"hasPrev":prev.is_some()}),
        ),
    }
}
pub(super) fn crawl_robots(c: &Context, o: &mut Vec<Value>) {
    let robots = c.robots_txt.as_deref().unwrap_or("");
    let available = c.robots_txt.is_some();
    let mut disallows = Vec::new();
    let mut agents = Vec::new();
    let mut group_has_rules = false;
    let mut delay = None;
    for line in crate::crawler::robots_lines(robots) {
        let record = line.split_once('#').map_or(line, |(record, _)| record);
        let Some((key, value)) = record.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if key == "user-agent" {
            if group_has_rules {
                agents.clear();
                group_has_rules = false;
            }
            if !value.is_empty() {
                agents.push(value);
            }
        } else if matches!(key.as_str(), "allow" | "disallow" | "crawl-delay") {
            group_has_rules = true;
            let Some(agent) = agents.iter().find(|agent| {
                ["*", "googlebot", "bingbot"]
                    .iter()
                    .any(|crawler| agent.eq_ignore_ascii_case(crawler))
            }) else {
                continue;
            };
            if key == "disallow" && !value.is_empty() {
                disallows.push(value.to_owned());
            }
            if key == "crawl-delay"
                && let Ok(seconds) = value.parse::<f64>()
                && seconds.is_finite()
                && seconds >= 0.
            {
                delay = Some((seconds, (*agent).to_owned()));
            }
        }
    }
    let paths: Vec<_> = disallows
        .iter()
        .filter(|s| {
            [
                "/css/",
                "/js/",
                "/assets/",
                "/static/",
                "/wp-content/",
                "/wp-includes/",
                "/themes/",
                "/scripts/",
                "/styles/",
            ]
            .iter()
            .any(|p| s.to_lowercase().starts_with(p))
        })
        .cloned()
        .collect();
    let ext: Vec<_> = disallows
        .iter()
        .filter(|s| {
            [".css", ".js"].iter().any(|p| {
                s.to_lowercase().contains(&format!("*{p}"))
                    || s.to_lowercase().ends_with(&format!("{p}$"))
            })
        })
        .cloned()
        .collect();
    let total = unique(paths.iter().chain(ext.iter()).cloned().collect()).len();
    o.push(if !available{not_measured("crawl-blocked-resources","No robots.txt content available to check",json!({"robotsTxtAvailable":false}),"could-not-verify")}else if disallows.is_empty(){pass("crawl-blocked-resources","No Disallow rules found in robots.txt",json!({"disallowRuleCount":0}))}else{let mut d=json!({"disallowRuleCount":disallows.len(),"blockedResourcePaths":paths,"blockedResourceExtensions":ext,"totalBlockedRules":total});if total==0{pass("crawl-blocked-resources","robots.txt contains no recognized CSS/JS blocking patterns",d)}else{let mut issues:Vec<String>=Vec::new();if !paths.is_empty(){issues.push(format!("{} path rule(s) blocking resource directories",paths.len()));}
if !ext.is_empty(){issues.push(format!("{} rule(s) blocking CSS/JS file extensions",ext.len()));}d["impact"]=json!("Search engines cannot render pages properly without CSS and JavaScript");d["recommendation"]=json!("Allow search engines to access CSS and JS files by removing or adjusting these Disallow rules");warn("crawl-blocked-resources",format!("robots.txt may block CSS/JS resources: {}",issues.join("; ")),d)}});
    o.push(if !available {
        not_measured(
            "crawl-crawl-delay",
            "No robots.txt content available to check",
            json!({"robotsTxtAvailable":false}),
            "could-not-verify",
        )
    } else if let Some((n, a)) = delay {
        let mut d = json!({"crawlDelay":n,"userAgent":a,"thresholdSeconds":10});
        if n > 10. {
            d["impact"] = json!(
                "High crawl-delay slows down content discovery and indexing by search engines"
            );
            d["recommendation"] = json!(
                "Reduce Crawl-delay to 1-10 seconds or remove it; Google ignores this directive"
            );
            warn(
                "crawl-crawl-delay",
                format!("Crawl-delay is {n} seconds (excessive for user-agent: {a})"),
                d,
            )
        } else {
            pass(
                "crawl-crawl-delay",
                format!("Crawl-delay is {n} second(s) for user-agent: {a} (reasonable)"),
                d,
            )
        }
    } else {
        pass(
            "crawl-crawl-delay",
            "No Crawl-delay directive found in robots.txt",
            json!({"hasCrawlDelay":false}),
        )
    });
    let declarations = crate::sitemap::parse_sitemap_declarations(robots);
    let (sms, invalid): (Vec<_>, Vec<_>) = declarations
        .into_iter()
        .partition(|href| crate::sitemap::sitemap_location(href).is_some());
    let id = "crawl-sitemap-in-robotstxt";
    o.push(if !available {
        not_measured(id, "No robots.txt content available to check", json!({"robotsTxtAvailable":false}), "could-not-verify")
    } else if !invalid.is_empty() {
        warn(id, format!("{} sitemap declaration(s) require an absolute HTTP or HTTPS URL", invalid.len()),
            json!({"sitemapDirectiveCount":sms.len(),"sitemapUrls":sms,"invalidDeclarationCount":invalid.len(),"recommendation":"Use an absolute URL in each Sitemap: directive."}))
    } else if sms.is_empty() {
        warn(id, "robots.txt does not reference a sitemap", json!({"sitemapDirectiveCount":0,"sitemapUrls":[],"impact":"Search engines may not discover the sitemap without a Sitemap: directive","recommendation":"Add a Sitemap: directive to robots.txt (e.g., Sitemap: https://example.com/sitemap.xml)"}))
    } else {
        pass(id, format!("robots.txt references {} sitemap(s)", sms.len()), json!({"sitemapDirectiveCount":sms.len(),"sitemapUrls":sms}))
    });
    let mut checked = 0;
    let mut blocked = Vec::new();
    for image in &c.images {
        if image.src.is_empty() {
            continue;
        }
        if let Ok(u) = c.url.join(&image.src) {
            if u.origin() != c.url.origin() {
                continue;
            }
            checked += 1;
            if !crate::engine::robots_allowed(robots, &u, "Googlebot-Image") {
                blocked.push(u.to_string());
            }
        }
    }
    let mut d = json!({"imageCount":checked,"blockedCount":blocked.len(),"blockedImages":blocked.iter().take(10).collect::<Vec<_>>()});
    o.push(if !available&&checked>0{not_measured("crawl-blocked-images","robots.txt was not fetched, so disallow status of image URLs is unknown",Value::Null,"could-not-verify")}else if blocked.is_empty(){pass("crawl-blocked-images",format!("No images are disallowed by robots.txt ({checked} checked)"),d)}else{d["impact"]=json!("Disallowed images cannot be crawled, so search engines cannot index them for image search.");d["recommendation"]=json!("Allow the image paths in robots.txt, or serve the images from a path that is not disallowed.");fail("crawl-blocked-images",format!("{} image URL(s) are disallowed by robots.txt",blocked.len()),d)});
    if c.rule_enabled("crawl-indexability-conflict") {
        let sources = ni_sources(c);
        let fetched;
        let (http_status, body) = match (c.robots_response_status, c.robots_txt.as_deref()) {
            (None, None) => {
                fetched = c
                    .fetch_url(c.url.join("/robots.txt").unwrap().as_str())
                    .ok();
                (
                    fetched.as_ref().map(|response| response.status),
                    fetched
                        .as_ref()
                        .filter(|response| response.status == 200)
                        .map(|response| response.html.as_str()),
                )
            }
            observed => observed,
        };
        let status = if http_status.is_some_and(robots_policy_absent) {
            "not-found"
        } else if body.is_some() {
            "accessible"
        } else {
            "error"
        };
        let matcher = crate::crawler::RobotsMatcher::for_product(
            body.filter(|_| status == "accessible").unwrap_or(""),
            "Googlebot",
        );
        let (allowed, matched) = matcher.decision(c.url.as_str());
        let blocked = !allowed;
        let matched = matched.filter(|_| blocked);
        let mut d = json!({"url":c.url.path(),"robotsTxtStatus":status,"robotsHttpStatus":http_status,"hasNoindex":!sources.is_empty(),"noindexSources":sources,"isDisallowedByRobotsTxt":if status == "error" {None} else {Some(blocked)},"matchedDisallowRule":matched});
        o.push(if status=="error"{not_measured("crawl-indexability-conflict","Could not access robots.txt to check for conflicts",d,"could-not-verify")}else if status=="not-found"{pass("crawl-indexability-conflict","The observed robots.txt response imposes no Googlebot restrictions",d)}else if blocked&&!sources.is_empty(){d["conflictType"]=json!("redundant-noindex");d["impact"]=json!("Search engines cannot crawl the page to see the noindex directive");d["recommendation"]=json!("Choose one method: either block in robots.txt OR use noindex, not both");warn("crawl-indexability-conflict","Page is blocked by robots.txt AND has noindex (redundant)",d)}else if !sources.is_empty(){d["conflictType"]=json!("none");d["note"]=json!("This is a valid configuration if you want the page crawlable but not indexed");pass("crawl-indexability-conflict","robots.txt allows crawling, noindex prevents indexing (functional but check if intentional)",d)}else if blocked{d["conflictType"]=json!("blocked-but-indexable");d["impact"]=json!("Page could still be indexed if linked from other sites");d["recommendation"]=json!("Add noindex if you want to guarantee no indexing, or allow crawling in robots.txt");warn("crawl-indexability-conflict",format!("Page blocked by robots.txt ({}) but has no noindex",matched.unwrap_or("null")),d)}else{pass("crawl-indexability-conflict","No indexability conflict detected",d)});
    }
}
fn bytes_fmt(n: u64) -> String {
    if n >= 1048576 {
        format!("{:.1} MB", n as f64 / 1048576.)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{n} bytes")
    }
}
fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
pub(super) fn date_parse(s: &str) -> Option<jiff::Timestamp> {
    crate::engine::parse_timestamp(s).or_else(|| {
        let date = jiff::civil::Date::strptime("%Y-%m-%d", s).ok()?;
        jiff::tz::Offset::UTC.to_timestamp(date.at(0, 0, 0, 0)).ok()
    })
}
pub(super) fn page_doc(c: &Context, p: &Value) -> crate::context::PeerDocument {
    c.peer_html(p).unwrap_or_default().into_document()
}
pub(super) fn page_can(c: &Context, p: &Value) -> Option<String> {
    let page_url = Url::parse(p["url"].as_str()?).ok()?;
    let chain = p["redirectChain"].as_array().map_or(&[][..], Vec::as_slice);
    let response_url = crate::context::final_response_url(&page_url, chain);
    let doc = page_doc(c, p);
    let html = doc
        .select(&scraper::Selector::parse("head link[rel~=canonical i][href]").unwrap())
        .next()
        .and_then(|element| element.value().attr("href"));
    let target = if let Some(href) = p["canonical"].as_str().or(html) {
        http_target(&html_canonical_base(&doc, response_url), href)
    } else {
        let href = canonical_from_link_header(p["headers"]["link"].as_str()?)?;
        http_target(&response_url, href)
    };
    target.map(|url| url.to_string())
}
fn page_ni(c: &Context, p: &Value) -> bool {
    page_restricts_indexing(c, p, "noindex")
}

fn observed_peer_noindex(c: &Context, page: &Value) -> Option<bool> {
    if c.peer_has_nonblank_html(page) {
        Some(page_ni(c, page))
    } else {
        page_restricts_indexing_using(page, "noindex", |_| false).then_some(true)
    }
}

fn page_restricts_indexing(c: &Context, p: &Value, restriction: &str) -> bool {
    page_restricts_indexing_using(p, restriction, |has_restriction| {
        document_restricts_indexing(&page_doc(c, p), has_restriction)
    })
}

fn page_restricts_indexing_using(
    p: &Value,
    restriction: &str,
    document: impl FnOnce(&dyn Fn(Vec<String>) -> bool) -> bool,
) -> bool {
    let restricted = |tokens: Vec<String>| {
        tokens
            .iter()
            .any(|directive| directive == restriction || directive == "none")
    };
    p[restriction] == true
        || p["headers"]["x-robots-tag"]
            .as_str()
            .map(crate::engine::google_header_directives)
            .is_some_and(restricted)
        || document(&restricted)
}

fn document_restricts_indexing(
    document: &scraper::Html,
    restricted: &dyn Fn(Vec<String>) -> bool,
) -> bool {
    document
        .select(&scraper::Selector::parse("meta[name=robots i],meta[name=googlebot i]").unwrap())
        .any(|meta| {
            meta.value()
                .attr("content")
                .map(crate::engine::robots_directive_tokens)
                .is_some_and(restricted)
        })
}
fn target_robots_permission(c: &Context, url: &str) -> Option<bool> {
    let target = Url::parse(url).ok()?;
    if target.origin() != c.document_url().origin() {
        return None;
    }
    if let Some(policy) = c.robots_txt.as_deref() {
        return Some(crate::engine::robots_allowed(policy, &target, "Googlebot"));
    }
    // Google treats a 4xx response other than rate limiting as absent robots policy.
    c.robots_response_status
        .is_some_and(robots_policy_absent)
        .then_some(true)
}

fn robots_policy_absent(status: u16) -> bool {
    matches!(status, 400..=428 | 430..=499)
}

fn page_response_is_observed(page: &Value) -> bool {
    page["blocked"] != true
        && page["error"].is_null()
        && page["statusCode"].as_u64().map_or_else(
            || page["html"].is_string(),
            |status| (200..300).contains(&status),
        )
}

pub(super) fn page_is_observed(c: &Context, page: &Value) -> bool {
    page_response_is_observed(page) && c.peer_has_nonblank_html(page)
}

// A fetched destination does not make the URL that redirected to it eligible.
pub(super) fn original_response_status(page: &Value) -> Option<u64> {
    let first = &page["redirectChain"][0];
    if first.is_null() {
        page["statusCode"].as_u64()
    } else {
        first["statusCode"]
            .as_u64()
            .or_else(|| first["status"].as_u64())
    }
}

fn orphan_ineligibility(c: &Context, page: &Value) -> Option<(&'static str, &'static str)> {
    let status = original_response_status(page);
    if status.is_some_and(|code| matches!(code, 301 | 302 | 303 | 307 | 308)) {
        return Some(("This URL redirects to another resource", "not-applicable"));
    }
    let Some(url) = page["url"].as_str() else {
        return Some((
            "The original URL is missing from the crawl evidence",
            "could-not-verify",
        ));
    };
    if page["blocked"] == true
        || page["disallowed"] == true
        || target_robots_permission(c, url) == Some(false)
    {
        return Some((
            "This URL is excluded by the observed crawl policy",
            "not-applicable",
        ));
    }
    if status.is_some_and(|code| matches!(code, 204 | 401 | 403 | 404 | 410))
        || observed_peer_noindex(c, page) == Some(true)
    {
        return Some((
            "This URL is not independently indexable in the observed crawl",
            "not-applicable",
        ));
    }
    if !page_is_observed(c, page) || (!page["redirectChain"][0].is_null() && status.is_none()) {
        return Some((
            "The original URL could not be verified as an eligible document",
            "could-not-verify",
        ));
    }
    if page_can(c, page).is_some_and(|canonical| !same_resource(&canonical, url)) {
        return Some((
            "This URL declares a different canonical URL",
            "not-applicable",
        ));
    }
    None
}

pub(crate) fn orphan_url_ineligibility(c: &Context) -> Option<(&'static str, &'static str)> {
    match find_page(c, c.url.as_str()) {
        Some(page) => orphan_ineligibility(c, &page),
        None => Some((
            "The original URL is missing from the crawl evidence",
            "could-not-verify",
        )),
    }
}

fn find_page(c: &Context, url: &str) -> Option<Value> {
    c.lookup_peer(crate::peers::Identity::Resource, &resource_key(url))
}
fn sitemap_absent(gaps: &[Value]) -> bool {
    gaps.iter().all(crate::sitemap::sitemap_absent)
}
fn sitemap_inventory_incomplete(c: &Context) -> bool {
    c.sitemap_inventory.as_deref().is_some_and(|inventory| {
        let gaps = inventory["gaps"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        inventory["skippedSitemaps"].as_u64().unwrap_or(0) > 0
            || (inventory["complete"] == false
                && (c.sitemap_content.is_some() || !sitemap_absent(gaps)))
    })
}
/// Preserve complete counts but retain only the examples the rule publishes.
struct Examples<T> {
    count: usize,
    items: Vec<T>,
}
impl<T> Examples<T> {
    fn new() -> Self {
        Self {
            count: 0,
            items: Vec::new(),
        }
    }
    fn push(&mut self, item: T) {
        self.count += 1;
        if self.items.len() < 10 {
            self.items.push(item)
        }
    }
    fn len(&self) -> usize {
        self.count
    }
    fn is_empty(&self) -> bool {
        self.count == 0
    }
    fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }
}

fn crawl_sitemap(c: &Context, links: &CrawlLinks, o: &mut Vec<Value>) {
    let smurl = c
        .sitemap_documents
        .first()
        .and_then(|d| d["url"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| c.url.join("/sitemap.xml").unwrap().to_string());
    let rurl = c.url.join("/robots.txt").unwrap().to_string();
    let index = c.sitemap_documents.iter().any(|d| d["isIndex"] == true)
        || c.sitemap_content
            .as_ref()
            .is_some_and(|s| re(r"(?i)<sitemapindex[\s>]").is_match(s));
    let total = c.sitemap_count();
    let incomplete = sitemap_inventory_incomplete(c);
    let build = || {
        let mut shared = Vec::new();
        let o = &mut shared;
        let host = c.url.host_str().unwrap_or("");
        let acceptable = vec![
            host.to_string(),
            if let Some(h) = host.strip_prefix("www.") {
                h.into()
            } else {
                format!("www.{host}")
            },
        ];
        let mut invalid = Examples::new();
        c.locations()
            .filter_map(|u| {
                let p = Url::parse(&u).ok()?;
                let h = p.host_str()?;
                if acceptable.iter().any(|a| a == h) {
                    None
                } else {
                    Some(json!({"url":u,"hostname":h}))
                }
            })
            .for_each(|row| invalid.push(row));
        let (unique_count, duplicate_count, dup) = if let Some(rows) = &c.sitemap_rows {
            rows.capture(rows.duplicates()).unwrap_or_default()
        } else {
            let mut seen = HashSet::new();
            let mut duplicates = HashSet::new();
            let mut dup = Vec::new();
            for u in c.sitemap_urls.iter() {
                let key = resource_key(u);
                if !seen.insert(key.clone()) && duplicates.insert(key.clone()) && dup.len() < 5 {
                    dup.push(key);
                }
            }
            (seen.len(), duplicates.len(), dup)
        };
        o.push(if c.sitemap_content.is_none(){not_measured("crawl-sitemap-domain","Could not find sitemap to validate",json!({"checkedUrls":[smurl,rurl]}),"could-not-verify")}else if total==0 && incomplete {not_measured("crawl-sitemap-domain","Sitemap coverage is incomplete",json!({"sitemapUrl":smurl,"isSitemapIndex":index}),"could-not-verify")}else if total==0{warn("crawl-sitemap-domain",if index{"Sitemap index contains no sitemap URLs"}else{"Sitemap contains no page URLs"},json!({"sitemapUrl":smurl,"isSitemapIndex":index}))}else{let mut d=json!({"sitemapUrl":smurl,"isSitemapIndex":index,"totalUrls":total,"uniqueUrls":unique_count,"expectedHostnames":acceptable,"invalidCount":invalid.len(),"invalidDomainUrls":invalid.iter().take(10).collect::<Vec<_>>()});if invalid.is_empty() && incomplete {not_measured("crawl-sitemap-domain","Not all sitemap documents could be verified",d,"could-not-verify")}else if invalid.is_empty(){pass("crawl-sitemap-domain",format!("All {} sitemap URLs belong to the expected domain",total),d)}else{let pct=invalid.len() as f64/total as f64*100.;if pct>10.{d["impact"]=json!("Search engines will ignore URLs that do not match the sitemap domain");d["recommendation"]=json!("Remove cross-domain URLs from the sitemap or fix incorrect domain formatting");fail("crawl-sitemap-domain",format!("{} of {} sitemap URLs ({pct:.1}%) have incorrect domain",invalid.len(),total),d)}else{d["recommendation"]=json!("Review and remove cross-domain URLs from the sitemap");warn("crawl-sitemap-domain",format!("{} sitemap URL(s) have different domain than expected",invalid.len()),d)}}});
        o.push(if total==0{not_measured("crawl-sitemap-duplicate-urls","No sitemap URLs available to check",json!({"sitemapAvailable":false}),if c.sitemap_content.is_none()||incomplete{"could-not-verify"}else{"not-applicable"})}else{let mut d=json!({"totalUrls":total,"uniqueUrls":unique_count,"duplicateCount":duplicate_count,"duplicates":dup});if duplicate_count==0 && incomplete {not_measured("crawl-sitemap-duplicate-urls","Not all sitemap entries could be checked for duplication",d,"could-not-verify")}else if duplicate_count==0{pass("crawl-sitemap-duplicate-urls",format!("All {} sitemap URLs are unique",total),d)}else{d["impact"]=json!("Duplicate URLs waste crawl budget and may confuse crawl priority");d["recommendation"]=json!("Remove duplicate entries from the sitemap");warn("crawl-sitemap-duplicate-urls",format!("Sitemap contains {} duplicate URL(s)",duplicate_count),d)}});
        let inventory = c.sitemap_inventory.as_deref();
        let skipped = inventory
            .and_then(|record| record["skippedSitemaps"].as_u64())
            .unwrap_or(0);
        let gaps = inventory
            .and_then(|record| record["gaps"].as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let fallback = if c.sitemap_documents.is_empty() && c.sitemap_inventory.is_none() {
            c.sitemap_content
                .as_deref()
                .filter(|content| !content.trim().is_empty())
                .map(|content| {
                    json!({"url":"sitemap","bytes":content.len(),"isIndex":index,
                "urlCount":crate::sitemap::sitemap_entries(content).count(),
                "sitemapCount":crate::sitemap::sitemap_children(content).count()})
                })
        } else {
            None
        };
        let documents = if c.sitemap_documents.is_empty() {
            fallback.as_slice()
        } else {
            c.sitemap_documents.as_slice()
        };
        let inventory_complete = !incomplete;
        for id in ["crawl-sitemap-size-limit", "crawl-sitemap-url-limit"] {
            let size = id.ends_with("size-limit");
            if size && let Some(large) = gaps.iter().find(|gap| gap["kind"] == "too-large") {
                o.push(fail(id, "The sitemap response exceeds the 50 MiB uncompressed limit", json!({
                    "largestSitemap":large["url"],"sizeBytesAtLeast":large["bytesAtLeast"],"maxSizeBytes":crate::sitemap::MAX_SITEMAP_BYTES,
                    "sitemapsChecked":c.sitemap_documents.len(),"skippedSitemaps":skipped,
                    "recommendation":"Split the sitemap into multiple smaller files using a sitemap index."
                })));
                continue;
            }
            let count = |document: &Value| {
                if size {
                    document["bytes"].as_u64()
                } else if document["isIndex"] == true {
                    document["sitemapCount"].as_u64()
                } else {
                    document["urlCount"].as_u64()
                }
            };
            let files = documents
                .iter()
                .filter_map(|file| count(file).map(|count| (file, count)))
                .collect::<Vec<_>>();
            let sitemaps_checked = files.len();
            let Some((largest, n)) = files.into_iter().max_by_key(|(_, count)| *count) else {
                o.push(not_measured(id,"No sitemap document measurement is available",json!({
                "sitemapsChecked":0,"skippedSitemaps":skipped,"sitemapAvailable":c.sitemap_content.is_some()
            }),if c.sitemap_content.is_none() && documents.is_empty() && sitemap_absent(gaps) {"not-applicable"} else {"could-not-verify"}));
                continue;
            };
            let file = largest["url"].as_str().unwrap_or("sitemap");
            let subject = if index || sitemaps_checked > 1 {
                format!("Sitemap {file}")
            } else {
                "Sitemap".into()
            };
            let entry_type = if largest["isIndex"] == true {
                "child sitemaps"
            } else {
                "URLs"
            };
            let max = if size { 52428800 } else { 50000 };
            let threshold = if size { 41943040 } else { 40000 };
            let mut d = if size {
                json!({"sizeBytes":n,"largestSitemap":file,"sitemapsChecked":sitemaps_checked,"skippedSitemaps":skipped,"sizeFormatted":bytes_fmt(n),"maxSizeBytes":max,"maxSizeFormatted":bytes_fmt(max)})
            } else {
                json!({"urlCount":n,"largestUrlCount":n,"largestSitemap":file,"sitemapsChecked":sitemaps_checked,"skippedSitemaps":skipped,"maxAllowed":max,"warnThreshold":threshold})
            };
            d["inventoryComplete"] = json!(inventory_complete);
            if !size && largest["isIndex"] == true {
                d["entryKind"] = json!("sitemaps");
            }
            let msg = if n > max {
                if size {
                    format!("{subject} is {}, exceeding the 50 MB limit", bytes_fmt(n))
                } else {
                    format!(
                        "{subject} contains {} {entry_type}, exceeding the 50,000 limit",
                        commas(n)
                    )
                }
            } else if n > threshold {
                if size {
                    format!("{subject} is {}, approaching the 50 MB limit", bytes_fmt(n))
                } else {
                    format!(
                        "{subject} contains {} {entry_type}, approaching the 50,000 limit",
                        commas(n)
                    )
                }
            } else if sitemaps_checked > 1 {
                if size {
                    format!(
                        "Largest of {} sitemaps is {} (within 50 MB limit)",
                        sitemaps_checked,
                        bytes_fmt(n)
                    )
                } else {
                    format!(
                        "Largest of {} sitemaps lists {} {entry_type} (within 50,000 limit)",
                        sitemaps_checked,
                        commas(n)
                    )
                }
            } else if size {
                format!("{subject} size is {} (within 50 MB limit)", bytes_fmt(n))
            } else {
                format!(
                    "{subject} contains {} {entry_type} (within 50,000 limit)",
                    commas(n)
                )
            };
            o.push(if n > max {
                d["impact"] = json!(if size {
                    "Search engines will reject sitemaps exceeding 50 MB uncompressed"
                } else {
                    "Search engines will reject sitemaps exceeding 50,000 URLs"
                });
                d["recommendation"] = json!(if size {
                    "Split the sitemap into multiple smaller files using a sitemap index"
                } else {
                    "Split the sitemap into multiple files using a sitemap index"
                });
                fail(id, msg, d)
            } else if n > threshold {
                d["recommendation"] =
                    json!("Consider splitting into multiple sitemaps before reaching the limit");
                warn(id, msg, d)
            } else if !inventory_complete {
                not_measured(
                    id,
                    "Sitemap inventory was only partially observed",
                    d,
                    "could-not-verify",
                )
            } else {
                pass(id, msg, d)
            });
        }
        shared
    };
    if let Some(rows) = &c.sitemap_rows {
        let (origin, findings) = rows.validation.get_or_init(|| (c.url.origin(), build()));
        if *origin == c.url.origin() {
            o.extend(findings.iter().cloned());
        } else {
            o.extend(build());
        }
    } else {
        o.extend(build());
    }
    let ni = noindex(c);
    let in_sm = ni && sitemap_contains_page(c);
    o.push(if !ni && (!(200..300).contains(&c.status) || c.html.trim().is_empty()) {not_measured("crawl-noindex-in-sitemap","No usable page response was available to verify noindex",Value::Null,"could-not-verify")}else if !ni{pass("crawl-noindex-in-sitemap","No noindex directive was observed",json!({"isNoindexed":false}))}else if in_sm{fail("crawl-noindex-in-sitemap","Page has noindex directive but is listed in sitemap (conflicting signals)",json!({"isNoindexed":true,"isInSitemap":true,"sitemapUrl":smurl,"isSitemapIndex":index,"impact":"Sitemaps indicate pages should be indexed; noindex contradicts this","recommendation":"Either remove the page from sitemap or remove the noindex directive"}))}else if c.sitemap_content.is_none()||incomplete{not_measured("crawl-noindex-in-sitemap","Page has noindex but could not verify sitemap status",json!({"isNoindexed":true,"sitemapChecked":false,"checkedUrls":[smurl,rurl]}),"could-not-verify")}else{pass("crawl-noindex-in-sitemap","Page has noindex and is not in sitemap (consistent)",json!({"isNoindexed":true,"isInSitemap":false,"sitemapUrl":smurl,"urlsChecked":total}))});
    let check_dates = || {
        let mut shared = Vec::new();
        let o = &mut shared;
        let entry_count = c.entry_rows().map_or(c.sitemap_entries.len(), |r| r.len);
        let mut dated = 0;
        let mut invalid = Vec::new();
        let mut future = Vec::new();
        let mut days = HashMap::<String, (usize, usize)>::new();
        for e in c.sitemap_items() {
            if let Some(s) = e["lastmod"].as_str() {
                dated += 1;
                if let Some(d) = crate::sitemap::parse_lastmod(s) {
                    if d.duration_since(
                        c.now
                            .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                            .unwrap_or_else(jiff::Timestamp::now),
                    ) > jiff::SignedDuration::from_hours(24)
                        && future.len() < 5
                    {
                        future.push(format!("{} ({s})", e["loc"].as_str().unwrap_or("")));
                    }
                    if c.entry_rows().is_none() {
                        let day = d.strftime("%Y-%m-%d").to_string();
                        let ordinal = days.len();
                        days.entry(day).or_insert((0, ordinal)).0 += 1;
                    }
                } else if invalid.len() < 5 {
                    invalid.push(format!("{} ({s})", e["loc"].as_str().unwrap_or("")));
                }
            }
        }
        let common = if let Some(rows) = c.entry_rows() {
            rows.capture(rows.common_day()).flatten()
        } else {
            days.into_iter()
                .max_by_key(|(_, entry)| *entry)
                .map(|(day, (count, _))| (day, count))
        };
        let mut d = json!({"entryCount":entry_count,"withLastmod":dated,"invalidDates":invalid,"futureDates":future,"mostCommonDateCount":common.as_ref().map(|d|d.1).unwrap_or(0)});
        if let Some((day, _)) = common {
            d["mostCommonDate"] = json!(day);
        }
        let id = "crawl-sitemap-lastmod";
        o.push(if !invalid.is_empty() {
            d["recommendation"] =
                json!("Use a W3C date or date-time, with a timezone if a time is present.");
            warn(id, format!("Invalid sitemap lastmod: {}", invalid[0]), d)
        } else if !future.is_empty() {
            warn(
                id,
                format!(
                    "{} sitemap entr(ies) declare a <lastmod> in the future: {}",
                    future.len(),
                    future[0]
                ),
                d,
            )
        } else if c.sitemap_content.is_none() || incomplete {
            not_measured(
                id,
                "Sitemap coverage is incomplete for checking lastmod values",
                d,
                "could-not-verify",
            )
        } else if dated == 0 && entry_count != 0 {
            d["recommendation"] = json!("Add lastmod when it reflects genuine content changes.");
            warn(
                id,
                format!(
                    "No sitemap entries declare optional lastmod values ({} URLs)",
                    entry_count
                ),
                d,
            )
        } else {
            pass(
                id,
                format!(
                    "Checked sitemap lastmod dates ({dated}/{} URLs dated)",
                    entry_count
                ),
                d,
            )
        });
        shared
    };
    if let Some(rows) = c.entry_rows() {
        let (when, findings) = rows.dates.get_or_init(|| (c.now, check_dates()));
        if *when == c.now {
            o.extend(findings.iter().cloned());
        } else {
            o.extend(check_dates());
        }
    } else {
        o.extend(check_dates());
    }
    let modified = c
        .select("script[type='application/ld+json']")
        .iter()
        .filter_map(|e| serde_json::from_str::<Value>(&e.inner_html()).ok())
        .find_map(|v| {
            fn find(v: &Value) -> Option<String> {
                if let Some(s) = v["dateModified"].as_str()
                    && let Some(m) = re(r"\d{4}-\d{2}-\d{2}").find(s)
                {
                    return Some(m.as_str().into());
                }
                if let Some(a) = v.as_array() {
                    for e in a {
                        if let Some(s) = find(e) {
                            return Some(s);
                        }
                    }
                }
                if let Some(a) = v["@graph"].as_array() {
                    for e in a {
                        if let Some(s) = find(e) {
                            return Some(s);
                        }
                    }
                }
                None
            }
            find(&v)
        });
    let recorded;
    let own = if let Some(rows) = c.entry_rows() {
        recorded = rows.capture(rows.first(c.url.as_str())).flatten();
        recorded.as_ref()
    } else {
        c.sitemap_entries.iter().find(|entry| {
            entry["loc"]
                .as_str()
                .is_some_and(|url| same_resource(url, c.url.as_str()))
        })
    };
    let lastmod = own
        .and_then(|entry| entry["lastmod"].as_str())
        .and_then(|date| {
            crate::sitemap::parse_lastmod(date)?;
            // dateModified is compared at authored calendar-day precision.
            date.get(..10).map(str::to_owned)
        });
    let mut d = json!({"modified":modified,"lastmod":lastmod});
    let id = "crawl-sitemap-date-drift";
    o.push(if let (Some(m), Some(l)) = (&modified, &lastmod) {
        if m == l {
            pass(id, format!("lastmod and dateModified are both {m}"), d)
        } else {
            d["recommendation"] = json!("Make lastmod and dateModified the same day, or stop publishing the one that is stale.");
            warn(id, format!("Sitemap lastmod {l} disagrees with schema dateModified {m}"), d)
        }
    } else if c.sitemap_content.is_none() || incomplete {
        not_measured(id, "Sitemap coverage is incomplete for comparing lastmod with dateModified", d, "could-not-verify")
    } else {
        pass(id, "No lastmod and dateModified pair to compare", d)
    });
    sitemap_cross(c, links, o);
}
fn visit_crawled_anchors(
    c: Option<&Context>,
    page: &Value,
    base: &Url,
    mut emit: impl FnMut(Url) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let html = c
        .map_or_else(
            || page["html"].as_str().map(Into::into),
            |context| context.peer_html(page),
        )
        .unwrap_or_default();
    if !page_response_is_observed(page) || html.trim().is_empty() {
        return Ok(());
    }
    let document = scraper::Html::parse_document(&html);
    if page_restricts_indexing_using(page, "nofollow", |restricted| {
        document_restricts_indexing(&document, restricted)
    }) {
        return Ok(());
    }
    if page["crawlLinks"].is_array() || page["_sonjooAnchorPage"].is_u64() {
        return crate::peers::Peers::visit_anchors(c, page, |link| {
            if link["isNoFollow"] != true
                && let Some(url) = link["href"]
                    .as_str()
                    .and_then(|href| crate::context::validate_url(href).ok())
                && url.host_str() == base.host_str()
                && !same_resource(url.as_str(), base.as_str())
            {
                emit(url)?;
            }
            Ok(())
        });
    }
    let selector = scraper::Selector::parse("a[href]").unwrap();
    document
        .select(&selector)
        .filter(|link| !crate::context::has_link_rel(*link, "nofollow"))
        .filter_map(|link| link.value().attr("href"))
        .filter(|href| !href.trim().is_empty() && !href.trim_start().starts_with('#'))
        .filter_map(|href| base.join(href).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str() == base.host_str())
        .filter(|url| !same_resource(url.as_str(), base.as_str()))
        .try_for_each(emit)
}
pub(crate) struct CrawlLinksCache {
    inventory: Weak<Vec<Value>>,
    links: OnceLock<Arc<CrawlLinks>>,
    inbound: OnceLock<Arc<crate::rules::group3::InboundGraph>>,
    near_duplicates:
        Mutex<HashMap<String, Arc<crate::rules::group2::near_duplicates::RuleAnalysis>>>,
    sitemap_cross: OnceLock<SitemapCrossRows>,
    sitemap_urls: OnceLock<NormalizedSitemapUrls>,
    incoming_hreflang: OnceLock<GraphStore>,
    pub(in crate::rules) international: OnceLock<GraphStore>,
}

struct SitemapCrossRows {
    urls: Arc<Vec<String>>,
    entries: Arc<Vec<Value>>,
    inventory: Option<Arc<Value>>,
    has_content: bool,
    document_origin: url::Origin,
    robots: Option<String>,
    rows: Vec<Value>,
}

impl SitemapCrossRows {
    fn new(context: &Context, links: &CrawlLinks) -> Self {
        Self {
            urls: Arc::clone(&context.sitemap_urls),
            entries: Arc::clone(&context.sitemap_entries),
            inventory: context.sitemap_inventory.clone(),
            has_content: context.sitemap_content.is_some(),
            document_origin: context.document_url().origin(),
            robots: context.robots_txt.clone(),
            rows: sitemap_cross_site(context, links),
        }
    }

    fn matches(&self, context: &Context) -> bool {
        Arc::ptr_eq(&self.urls, &context.sitemap_urls)
            && Arc::ptr_eq(&self.entries, &context.sitemap_entries)
            && match (&self.inventory, &context.sitemap_inventory) {
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
            && self.has_content == context.sitemap_content.is_some()
            && self.document_origin == context.document_url().origin()
            && self.robots == context.robots_txt
    }
}

struct NormalizedSitemapUrls {
    urls: Arc<Vec<String>>,
    allow_query_params: Vec<String>,
    drop_query_prefixes: Vec<String>,
    normalized: GraphStore,
}

pub(crate) fn sitemap_contains_page(c: &Context) -> bool {
    let key = c.normalize_site_url(c.url.as_str());
    if let Some(rows) = &c.sitemap_rows {
        return rows.capture(rows.contains(&key)).unwrap_or(false);
    }
    if let Some(cache) = c.crawl_links.as_ref().filter(|cache| cache.matches(c)) {
        let filters = &c.url_filter_options;
        let index = cache.sitemap_urls.get_or_init(|| NormalizedSitemapUrls {
            urls: Arc::clone(&c.sitemap_urls),
            allow_query_params: filters.allow_query_params.clone(),
            drop_query_prefixes: filters.drop_query_prefixes.clone(),
            normalized: GraphStore::build(|db| {
                db.execute_batch("CREATE TABLE normalized(url TEXT PRIMARY KEY) WITHOUT ROWID")?;
                let mut add = db.prepare("INSERT OR IGNORE INTO normalized VALUES(?1)")?;
                for url in c.sitemap_urls.iter() {
                    add.execute([c.normalize_site_url(url)])?;
                }
                Ok(())
            }),
        });
        if Arc::ptr_eq(&index.urls, &c.sitemap_urls)
            && index.allow_query_params == filters.allow_query_params
            && index.drop_query_prefixes == filters.drop_query_prefixes
        {
            return index.normalized.read(|db| {
                Ok(db
                    .prepare_cached("SELECT 1 FROM normalized WHERE url=?1")?
                    .exists([key])?)
            });
        }
    }
    c.sitemap_urls
        .iter()
        .any(|url| c.normalize_site_url(url) == key)
}

impl CrawlLinksCache {
    pub(crate) fn check(&self) -> anyhow::Result<()> {
        for index in self
            .near_duplicates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
        {
            index.check()?;
        }
        if let Some(graph) = self.links.get() {
            graph.db.check()?;
        }
        if let Some(index) = self.sitemap_urls.get() {
            index.normalized.check()?;
        }
        if let Some(index) = self.incoming_hreflang.get() {
            index.check()?;
        }
        if let Some(index) = self.international.get() {
            index.check()?;
        }
        if let Some(graph) = self.inbound.get() {
            graph.check()?;
        }
        Ok(())
    }
    pub(crate) fn new(inventory: &Arc<Vec<Value>>) -> Self {
        Self {
            inventory: Arc::downgrade(inventory),
            links: OnceLock::new(),
            inbound: OnceLock::default(),
            near_duplicates: Mutex::default(),
            sitemap_cross: OnceLock::default(),
            sitemap_urls: OnceLock::default(),
            incoming_hreflang: OnceLock::default(),
            international: OnceLock::default(),
        }
    }

    pub(crate) fn matches(&self, context: &Context) -> bool {
        std::ptr::eq(self.inventory.as_ptr(), Arc::as_ptr(&context.site_pages))
    }

    pub(crate) fn inbound(&self, context: &Context) -> Arc<crate::rules::group3::InboundGraph> {
        // Each edge is classified against its own document host in InboundGraph.
        Arc::clone(
            self.inbound
                .get_or_init(|| Arc::new(crate::rules::group3::InboundGraph::new(context))),
        )
    }

    pub(crate) fn near_duplicates(
        &self,
        key: String,
        build: impl FnOnce() -> crate::rules::group2::near_duplicates::RuleAnalysis,
    ) -> Arc<crate::rules::group2::near_duplicates::RuleAnalysis> {
        Arc::clone(
            self.near_duplicates
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .entry(key)
                .or_insert_with(|| Arc::new(build())),
        )
    }
}

pub(super) struct CrawlLinks {
    db: GraphStore,
    targets: usize,
    has_discovery: bool,
}

pub(super) fn crawl_links(c: &Context) -> Arc<CrawlLinks> {
    let build = || Arc::new(CrawlLinks::from_source(c.peer_rows(), Some(c)));
    if let Some(cache) = &c.crawl_links
        && cache.matches(c)
    {
        return Arc::clone(cache.links.get_or_init(build));
    }
    build()
}

fn has_source(sources: &[Value], source: &str) -> bool {
    sources.iter().any(|value| value == source)
}

fn has_link_source(sources: &[Value]) -> bool {
    has_source(sources, "link") || has_source(sources, "javascript")
}

#[cfg(test)]
impl Default for CrawlLinks {
    fn default() -> Self {
        Self::from_inventory(&[])
    }
}
impl CrawlLinks {
    #[cfg(test)]
    fn from_inventory(pages: &[Value]) -> Self {
        Self::from_source(pages.iter().cloned(), None)
    }

    fn from_source(pages: impl Iterator<Item = Value>, context: Option<&Context>) -> Self {
        let mut has_discovery = false;
        let mut targets = 0;
        let db = GraphStore::build(|db| {
            Self::schema(db)?;
            for page in pages {
                has_discovery |= page["discoverySources"].is_array();
                let Some(base) = page["url"].as_str().and_then(|v| Url::parse(v).ok()) else {
                    continue;
                };
                let source = resource_key(base.as_str());
                db.execute("DELETE FROM seen_links", [])?;
                let mut seen = db.prepare_cached("INSERT OR IGNORE INTO seen_links VALUES(?1)")?;
                visit_crawled_anchors(context, &page, &base, |target| {
                    let key = resource_key(target.as_str());
                    if seen.execute([&key])? == 1 {
                        Self::add(db, &key, base.as_str(), &source)?;
                    }
                    Ok(())
                })?;
                if let Some(sources) = page["discoverySources"].as_array()
                    && !has_source(sources, "entry")
                {
                    Self::candidate(db, &source, !has_link_source(sources))?;
                }
            }
            targets = db.query_row(
                "SELECT count(*) FROM (SELECT DISTINCT dst FROM links)",
                [],
                |r| r.get(0),
            )?;
            Self::propagate(db)
        });
        Self {
            db,
            targets,
            has_discovery,
        }
    }

    fn schema(db: &rusqlite::Connection) -> anyhow::Result<()> {
        db.execute_batch("CREATE TABLE links(dst TEXT,src TEXT,key TEXT);
            CREATE TABLE seen_links(url TEXT PRIMARY KEY) WITHOUT ROWID;
            CREATE INDEX links_to ON links(dst);
            CREATE INDEX links_from ON links(key);
            CREATE TABLE candidates(url TEXT PRIMARY KEY,seed INTEGER,remaining INTEGER,done INTEGER DEFAULT 0) WITHOUT ROWID;
            CREATE INDEX ready ON candidates(url) WHERE remaining=0 AND done=0;")?;
        Ok(())
    }
    fn add(db: &rusqlite::Connection, dst: &str, src: &str, key: &str) -> anyhow::Result<()> {
        db.prepare_cached("INSERT INTO links VALUES(?1,?2,?3)")?
            .execute(params![dst, src, key])?;
        Ok(())
    }
    fn candidate(db: &rusqlite::Connection, url: &str, seed: bool) -> anyhow::Result<()> {
        db.prepare_cached("INSERT INTO candidates(url,seed) VALUES(?1,?2) ON CONFLICT(url) DO UPDATE SET seed=max(seed,?2)")?.execute(params![url,seed])?;
        Ok(())
    }
    // NULL means there are no recorded linkers. Such a candidate, an
    // unseeded cycle or an external dependency cannot prove isolation.
    fn propagate(db: &rusqlite::Connection) -> anyhow::Result<()> {
        db.execute_batch(
            "UPDATE candidates SET remaining=CASE WHEN seed THEN 0 ELSE
            nullif((SELECT count(*) FROM links WHERE dst=url),0) END;",
        )?;
        let mut pop=db.prepare("UPDATE candidates SET done=1 WHERE url=(SELECT url FROM candidates WHERE remaining=0 AND done=0 LIMIT 1) RETURNING url")?;
        let mut outgoing = db.prepare("SELECT dst FROM links WHERE key=?1")?;
        let mut decrement =
            db.prepare("UPDATE candidates SET remaining=remaining-1 WHERE url=?1 AND remaining>0")?;
        while let Some(url) = pop.query_row([], |r| r.get::<_, String>(0)).optional()? {
            let mut rows = outgoing.query([url])?;
            while let Some(row) = rows.next()? {
                decrement.execute([row.get_ref(0)?.as_str()?])?;
            }
        }
        Ok(())
    }
    fn linked(&self, key: &str) -> bool {
        self.db.read(|db| {
            Ok(db
                .prepare_cached("SELECT 1 FROM links WHERE dst=?1")?
                .exists([key])?)
        })
    }
    fn count(&self, url: &str) -> usize {
        self.db.read(|db| {
            Ok(db
                .prepare_cached("SELECT count(*) FROM links WHERE dst=?1")?
                .query_row([resource_key(url)], |r| r.get(0))?)
        })
    }
    pub(super) fn referring_pages(&self, target: &str) -> Vec<String> {
        self.db.read(|db| {
            let mut stmt =
                db.prepare_cached("SELECT DISTINCT src FROM links WHERE dst=?1 LIMIT 20")?;
            let rows = stmt.query_map([resource_key(target)], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }
    fn inbound(&self, target: &str) -> Vec<String> {
        self.db.read(|db| {
            let mut stmt =
                db.prepare_cached("SELECT src FROM links WHERE dst=?1 ORDER BY rowid")?;
            let rows = stmt.query_map([resource_key(target)], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }
    #[cfg(test)]
    fn isolated(&self) -> HashSet<String> {
        self.db.read(|db| {
            let mut stmt = db.prepare("SELECT url FROM candidates WHERE done=1")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }
}

fn sitemap_cross(c: &Context, links: &CrawlLinks, o: &mut Vec<Value>) {
    let cached = c
        .crawl_links
        .as_ref()
        .filter(|cache| cache.matches(c))
        .map(|cache| {
            cache
                .sitemap_cross
                .get_or_init(|| SitemapCrossRows::new(c, links))
        });
    if let Some(cached) = cached.filter(|cached| cached.matches(c)) {
        o.extend(cached.rows.iter().cloned());
    } else {
        o.extend(sitemap_cross_site(c, links));
    }
    sitemap_page_membership(c, o);
}

fn sitemap_cross_site(c: &Context, links: &CrawlLinks) -> Vec<Value> {
    let mut o = Vec::with_capacity(5);
    let total = c.sitemap_count();
    let incomplete = sitemap_inventory_incomplete(c);
    let observed_sitemap_absence = c.sitemap_content.is_none()
        && c.sitemap_documents.is_empty()
        && c.sitemap_inventory
            .as_ref()
            .and_then(|inventory| inventory["gaps"].as_array())
            .is_some_and(|gaps| !gaps.is_empty() && sitemap_absent(gaps));
    let origin = c.document_url().origin();
    let robots = c
        .robots_txt
        .as_deref()
        .map(|body| crate::crawler::RobotsMatcher::new(body, "Googlebot"));
    let robots_absent = c.robots_response_status.is_some_and(robots_policy_absent);
    let mut checked = 0;
    let mut missing = 0;
    let mut unknown_robots = 0;
    let mut errors5 = Examples::new();
    let mut errors4 = Examples::new();
    let mut redirects = Examples::new();
    let mut timed = Examples::new();
    let mut canonicals = Examples::new();
    let mut canonicals_unavailable = Examples::new();
    let mut disallowed = Examples::new();
    let mut seen = HashSet::new();
    let mut forbidden = 0;
    let mut inspect = |u: &str| {
        let permission = Url::parse(u)
            .ok()
            .filter(|target| target.origin() == origin)
            .and_then(|_| {
                robots
                    .as_ref()
                    .map(|policy| policy.is_allowed(u))
                    .or_else(|| robots_absent.then_some(true))
            });
        match permission {
            Some(false) => disallowed.push(u.to_owned()),
            None => unknown_robots += 1,
            _ => {}
        }
        let Some(p) = find_page(c, u) else {
            missing += 1;
            canonicals_unavailable.push(u.to_owned());
            return;
        };
        let status = original_response_status(&p).filter(|status| *status > 0);
        checked += usize::from(status.is_some());
        forbidden += usize::from(status == Some(403));
        match status {
            Some(s) if s >= 500 => errors5.push(json!({"url":u,"statusCode":s})),
            Some(s) if s >= 400 => errors4.push(json!({"url":u,"statusCode":s})),
            Some(s) if s >= 300 => redirects.push(json!({"url":u,"statusCode":s})),
            None => timed.push(u.to_owned()),
            _ => {}
        }
        if !page_is_observed(c, &p) || status.is_some_and(|status| !(200..300).contains(&status)) {
            canonicals_unavailable.push(u.to_owned());
        } else if let Some(can) = page_can(c, &p)
            && !same_resource(&can, u)
        {
            canonicals.push(json!({"url":u,"canonical":can}));
        }
    };
    let distinct = if let Some(rows) = &c.sitemap_rows {
        rows.capture(rows.unique(inspect)).unwrap_or_default()
    } else {
        for url in c.sitemap_urls.iter() {
            if seen.insert(resource_key(url)) {
                inspect(url);
            }
        }
        seen.len()
    };
    for id in [
        "crawl-sitemap-non-200",
        "crawl-sitemap-non-canonical",
        "crawl-sitemap-disallowed",
        "crawl-sitemap-cross-duplicates",
    ] {
        if c.peer_count() == 0
            && (total == 0 || matches!(id, "crawl-sitemap-non-200" | "crawl-sitemap-non-canonical"))
        {
            o.push(not_measured(
                id,
                "This comparison needs observations from a crawl",
                Value::Null,
                "needs-crawl",
            ));
            continue;
        }
        if total == 0 {
            o.push(not_measured(
                id,
                "No sitemap URLs available to check",
                Value::Null,
                if !incomplete
                    && (c.sitemap_content.is_some()
                        || id == "crawl-sitemap-non-canonical" && observed_sitemap_absence)
                {
                    "not-applicable"
                } else {
                    "could-not-verify"
                },
            ));
            continue;
        }
        let mut d =
            json!({"sitemapUrlCount":distinct,"checkedCount":checked,"notCrawledCount":missing});
        if incomplete {
            d["inventoryComplete"] = json!(false);
        }
        o.push(match id {
            "crawl-sitemap-non-200" => {
                d["serverErrorCount"] = json!(errors5.len());
                d["clientErrorCount"] = json!(errors4.len());
                d["forbiddenCount"] = json!(forbidden);
                d["redirectCount"] = json!(redirects.len());
                d["timedOutCount"] = json!(timed.len());
                d["serverErrors"] = json!(errors5.iter().take(10).collect::<Vec<_>>());
                d["clientErrors"] = json!(errors4.iter().take(10).collect::<Vec<_>>());
                d["redirects"] = json!(redirects.iter().take(10).collect::<Vec<_>>());
                d["timedOutUrls"] = json!(timed.iter().take(10).collect::<Vec<_>>());
                let http_summary = |rows: &Examples<Value>, label: &str| {
                    let example = &rows.items[0];
                    format!("{} {label} (e.g. {} returned HTTP {})", rows.len(),
                        example["url"].as_str().unwrap_or_default(),
                        example["statusCode"])
                };
                if !errors5.is_empty() || !errors4.is_empty() || !redirects.is_empty() {
                    let issues = [(&errors4, "client error(s)"), (&errors5, "server error(s)"), (&redirects, "redirect(s)")]
                        .into_iter()
                        .filter(|(rows, _)| !rows.is_empty())
                        .map(|(rows, label)| http_summary(rows, label))
                        .collect::<Vec<_>>().join("; ");
                    let message = format!("Sitemap entries returned {issues}");
                    let errors = !errors4.is_empty() || !errors5.is_empty();
                    d["recommendation"] = json!(match (errors, redirects.is_empty()) {
                        (true, false) => "Fix the erroring URLs or remove them from the sitemap. Replace redirecting entries with their intended final URLs.",
                        (true, true) => "Fix the erroring URLs or remove them from the sitemap.",
                        _ => "List the intended final URL instead of the redirecting URL.",
                    });
                    if errors { fail(id, message, d) } else { warn(id, message, d) }
                } else if missing > 0 || !timed.is_empty() || incomplete {
                    not_measured(id, "HTTP status was not verified across the complete sitemap inventory", d, "could-not-verify")
                } else {
                    pass(id, format!("All {checked} crawled sitemap URLs returned a success status"), d)
                }
            }
            "crawl-sitemap-non-canonical" => {
                d["canonicalCheckedCount"] = json!(distinct - canonicals_unavailable.len());
                d["canonicalisedCount"] = json!(canonicals.len());
                d["canonicalisedUrls"] = json!(canonicals.iter().take(10).collect::<Vec<_>>());
                if !canonicals.is_empty() {
                    d["recommendation"] = json!("List the intended canonical targets instead of URLs that canonicalise away.");
                    fail(id, format!("{} sitemap URL(s) declare a different canonical URL", canonicals.len()), d)
                } else if !canonicals_unavailable.is_empty() || incomplete {
                    d["uncheckedCanonicalUrls"] = json!(canonicals_unavailable.iter().take(10).collect::<Vec<_>>());
                    not_measured(id, "Canonical state was not verified across the complete sitemap inventory", d, "could-not-verify")
                } else {
                    pass(id, format!("No observed sitemap URL declares a different canonical URL ({checked} checked)"), d)
                }
            }
            "crawl-sitemap-disallowed" => {
                d["disallowedCount"] = json!(disallowed.len());
                d["disallowedUrls"] = json!(disallowed.iter().take(10).collect::<Vec<_>>());
                d["uncheckedRobotsCount"] = json!(unknown_robots);
                if !disallowed.is_empty() {
                    d["recommendation"] = json!("Remove the URLs from the sitemap or allow them in robots.txt, according to intent.");
                    fail(id, format!("{} sitemap URL(s) are disallowed by robots.txt", disallowed.len()), d)
                } else if unknown_robots > 0 || incomplete {
                    not_measured(id, "Robots policy was not verified across the complete sitemap inventory", d, "could-not-verify")
                } else {
                    pass(id, format!("No sitemap URLs are disallowed by the observed robots policy ({} checked)", distinct), d)
                }
            }
            _ => sitemap_cross_duplicates(c, incomplete, &seen,distinct),
        });
    }
    let id = "crawl-sitemap-orphan-urls";
    if c.peer_count() == 0 {
        o.push(not_measured(
            id,
            "Orphan detection needs links from a crawl",
            Value::Null,
            "needs-crawl",
        ));
        return o;
    }
    if distinct == 0 {
        o.push(not_measured(
            id,
            "No sitemap URLs are available for comparing observed inbound links",
            json!({"sitemapUrlCount":0}),
            if observed_sitemap_absence {
                "not-applicable"
            } else {
                "could-not-verify"
            },
        ));
        return o;
    }
    let first = &c.peer_at(0).unwrap_or_default();
    let entry = first
        .get("linkedGraphEntry")
        .unwrap_or(&first["url"])
        .as_str()
        .map(resource_key);
    let graph_incomplete = first["linkedGraphIncomplete"] == true;
    let linked = |key: &str| links.linked(key);
    let reached = links.targets + usize::from(entry.as_deref().is_some_and(|key| !linked(key)));
    let mut seen_orphans = HashSet::new();
    let mut eligible = 0;
    let mut orphans = Examples::new();
    let mut unknown = 0;
    let mut unverified = Vec::new();
    let mut assess = |url: &str| {
        let key = resource_key(url);
        if entry.as_ref() == Some(&key) {
            return;
        }
        let eligibility = find_page(c, url).map(|page| orphan_ineligibility(c, &page));
        match eligibility {
            Some(Some((_, "not-applicable"))) => {}
            Some(None) if linked(&key) => eligible += 1,
            Some(None) if !graph_incomplete => {
                eligible += 1;
                orphans.push(key);
            }
            _ => {
                unknown += 1;
                if unverified.len() < 10 {
                    unverified.push(key);
                }
            }
        }
    };
    if let Some(rows) = &c.sitemap_rows {
        rows.capture(rows.unique(assess));
    } else {
        for url in c.sitemap_urls.iter() {
            if seen_orphans.insert(resource_key(url)) {
                assess(url);
            }
        }
    }
    let mut d = json!({"crawledUrlCount":reached,"eligibleCount":eligible,"sitemapUrlCount":distinct,"orphanCount":orphans.len(),
        "orphanUrls":orphans.iter().take(10).collect::<Vec<_>>(),"unverifiedUrlCount":unknown,
        "unverifiedUrls":unverified,"crawlGraphComplete":!graph_incomplete,"inventoryComplete":!incomplete});
    o.push(if !orphans.is_empty() {
        d["recommendation"] = json!("Check and add internal links from relevant pages if these URLs should be discoverable.");
        warn(id, format!("{} observed sitemap URL(s) have no observed followable inbound link in the audited crawl", orphans.len()), d)
    } else if incomplete || unknown > 0 {
        not_measured(id, "The sitemap inventory or inbound link evidence is incomplete", d, "could-not-verify")
    } else if eligible == 0 {
        not_measured(id, "No eligible sitemap URLs remain for orphan detection", d, "not-applicable")
    } else {
        pass(id, "No orphan sitemap URLs were found in the audited crawl", d)
    });
    o
}

fn sitemap_cross_duplicates(
    c: &Context,
    incomplete: bool,
    listed: &HashSet<String>,
    distinct: usize,
) -> Value {
    let id = "crawl-sitemap-cross-duplicates";
    let (tracked, count, examples) = if let Some(rows) = c.entry_rows() {
        rows.capture(rows.sources()).unwrap_or_default()
    } else {
        let recorded = c
            .sitemap_inventory
            .as_deref()
            .and_then(|inventory| inventory["urlSources"].as_object());
        let mut sources = std::collections::BTreeMap::<String, Vec<&str>>::new();
        let mut track = |url: &str, source| {
            let key = resource_key(url);
            if !c.sitemap_rows.as_ref().map_or_else(
                || listed.contains(&key),
                |rows| rows.capture(rows.first(url)).flatten().is_some(),
            ) {
                return;
            }
            let documents = sources.entry(key).or_default();
            if !documents.contains(&source) {
                documents.push(source);
            }
        };
        if let Some(recorded) = recorded {
            for (url, values) in recorded {
                for source in values
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    track(url, source);
                }
            }
        } else {
            for entry in c.sitemap_entries.iter() {
                if let (Some(url), Some(source)) = (entry["loc"].as_str(), entry["source"].as_str())
                {
                    track(url, source);
                }
            }
        }
        if recorded.is_none() && sources.is_empty() {
            return not_measured(
                id,
                "Which sitemap documents declared each URL was not recorded, so cross-sitemap duplication cannot be checked",
                Value::Null,
                "could-not-verify",
            );
        }
        let mut duplicates = sources.iter().filter(|(_, s)| s.len() > 1);
        let examples = duplicates
            .by_ref()
            .take(10)
            .map(|(url, s)| json!({"url":url,"sitemaps":s}))
            .collect::<Vec<_>>();
        let count = examples.len() + duplicates.count();
        (sources.len(), count, examples)
    };
    let mut d = json!({"sitemapUrlCount":c.sitemap_count(),"trackedUrlCount":tracked,
        "duplicateCount":count,"duplicateUrls":examples});
    if count > 0 {
        d["impact"] = json!(
            "Overlapping sitemap declarations are harmless to crawlers but usually signal unclear sitemap ownership."
        );
        d["recommendation"] =
            json!("Assign each URL to a single sitemap so coverage reporting stays meaningful.");
        warn(
            id,
            format!("{count} URL(s) are declared in more than one sitemap document"),
            d,
        )
    } else if incomplete || tracked < distinct {
        d["uncheckedUrlCount"] = json!(distinct - tracked);
        not_measured(
            id,
            "Not all sitemap source documents could be checked for duplication",
            d,
            "could-not-verify",
        )
    } else {
        pass(
            id,
            format!(
                "No URL is declared by more than one sitemap document ({} URLs tracked)",
                tracked
            ),
            d,
        )
    }
}

fn sitemap_page_membership(c: &Context, o: &mut Vec<Value>) {
    let id = "crawl-indexable-not-in-sitemap";
    let incomplete = sitemap_inventory_incomplete(c);
    let gaps = c
        .sitemap_inventory
        .as_deref()
        .and_then(|value| value["gaps"].as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let why = crate::sitemap::describe_sitemap_gaps(gaps);
    let eligibility = find_page(c, c.url.as_str()).map_or_else(
        || Some("not in the crawl records".into()),
        |page| crate::config::page_eligibility(c, &page, id),
    );
    o.push(if c.peer_count()==0 {
        not_measured(id, "Needs a crawl to compare pages with the sitemap - run with --crawl", Value::Null, "needs-crawl")
    } else if let Some(reason) = eligibility {
        not_measured(id, format!("Not checked: {reason}"), Value::Null, "not-compared")
    } else if sitemap_contains_page(c) {
        pass(id, "The page is listed in the sitemap",
            if incomplete { json!({"inventoryComplete":false}) } else { Value::Null })
    } else if incomplete {
        not_measured(id, format!("The sitemap could not be read in full ({why})"), Value::Null, "could-not-verify")
    } else if c.sitemap_count()==0 {
        not_measured(id, "No sitemap was found (technical-sitemap-exists reports it)", Value::Null, "not-applicable")
    } else {
        warn(id, "An indexable page is missing from the sitemap", json!({"url":c.url.as_str(),"recommendation":"Add the page to the XML sitemap if intended for indexing."}))
    });
}
fn page_hreflang(c: &Context, p: &Value) -> Vec<(String, String)> {
    let Some(base) = p["url"].as_str().and_then(|s| Url::parse(s).ok()) else {
        return vec![];
    };
    let mut pairs: Vec<(String, String)> = Vec::new();
    for e in page_doc(c, p)
        .select(&scraper::Selector::parse("link[rel=alternate][hreflang][href]").unwrap())
    {
        let code = e.value().attr("hreflang").unwrap().to_lowercase();
        if code.is_empty() {
            continue;
        }
        if let Some(url) = e.value().attr("href").and_then(|s| base.join(s).ok()) {
            if let Some(pair) = pairs.iter_mut().find(|pair| pair.0 == code) {
                pair.1 = url.to_string();
            } else {
                pairs.push((code, url.to_string()));
            }
        }
    }
    pairs
}
pub(super) fn crawl_cross(c: &Context, links: &CrawlLinks, o: &mut Vec<Value>) {
    let authored_canonical = preferred_canonical(c);
    let can = authored_canonical
        .as_ref()
        .and_then(|(base, href)| http_target(base, href))
        .map(|u| u.to_string());
    let url = c.url.as_str();
    for id in [
        "crawl-canonical-to-noindex",
        "crawl-canonical-to-disallowed",
    ] {
        let check_robots = id.ends_with("disallowed");
        o.push(if authored_canonical.is_none() {
            not_measured(id, "No canonical destination was declared", json!({"canonical":null}), "not-applicable")
        } else if c.peer_count()==0 {
            not_measured(id, "Checking the canonical target needs per-page crawl state - run with --crawl to build it", Value::Null, "needs-crawl")
        } else if let Some(target) = &can {
            let mut details = json!({"canonical":target});
            if same_resource(target, url) {
                not_measured(id, "A self-referencing canonical has no separate destination to check",
                    details, "not-applicable")
            } else {
                let blocked = if check_robots {
                    target_robots_permission(c, target).map(|allowed| !allowed)
                } else {
                    find_page(c, target).filter(page_response_is_observed)
                        .and_then(|page| observed_peer_noindex(c, &page))
                };
                match blocked {
                    Some(true) => {
                        details["impact"] = json!(if check_robots {"The canonical target cannot be fetched to confirm the canonical signal."} else {"The page delegates indexing to a URL that asks not to be indexed, so search engines may index neither."});
                        details["recommendation"] = json!(if check_robots {"Allow the canonical target in robots.txt, or point the canonical at a crawlable URL."} else {"Point the canonical at an indexable URL, or remove noindex from the canonical target."});
                        fail(id, if check_robots {"Canonical points to a URL disallowed by robots.txt"} else {"Canonical points to a URL that is noindex"}, details)
                    }
                    Some(false) => pass(id, if check_robots {"Canonical target is allowed by the observed robots.txt policy"} else {"Canonical target has no observed noindex directive"}, details),
                    None => not_measured(id, if check_robots {"The canonical target robots.txt state is unknown"} else {"The canonical target noindex state is unknown"}, details, "could-not-verify")
                }
            }
        } else {
            not_measured(id, "The declared canonical could not be resolved for a destination check",
                json!({"canonical":null}), "could-not-verify")
        });
    }
    let mut path = vec![url.to_string()];
    let mut target_can = None;
    let mut unknown = false;
    let mut looped = false;
    let mut chained = false;
    if let Some(first) = &can
        && !same_resource(first, url)
    {
        path.push(first.clone());
        let mut current = first.clone();
        for _ in 0..1000 {
            if let Some(p) = find_page(c, &current)
                .filter(|page| page_is_observed(c, page) || page["canonical"].is_string())
            {
                // The final response body belongs to the redirect destination.
                if matches!(
                    original_response_status(&p),
                    Some(301 | 302 | 303 | 307 | 308)
                ) {
                    break;
                }
                if let Some(n) = page_can(c, &p) {
                    if same_resource(&n, &current) {
                        break;
                    }
                    if target_can.is_none() {
                        target_can = Some(n.clone());
                    }
                    chained = true;
                    if path.iter().any(|s| same_resource(s, &n)) {
                        path.push(n);
                        looped = true;
                        break;
                    }
                    path.push(n.clone());
                    current = n;
                } else {
                    break;
                }
            } else {
                unknown = true;
                break;
            }
        }
    }
    for id in ["crawl-canonical-chain", "crawl-canonical-loop"] {
        o.push(if c.peer_count()==0{not_measured(id,"Following the canonical chain needs per-page crawl state - run with --crawl to build it",Value::Null,"needs-crawl")}else if can.is_none(){pass(id,"No canonical tag declared",Value::Null)}else if can.as_ref().is_some_and(|s|same_resource(s,url)){pass(id,"Canonical is self-referencing",Value::Null)}else if looped{if id.ends_with("chain"){pass(id,"Canonical forms a loop - reported by crawl-canonical-loop",json!({"path":path}))}else{fail(id,"Canonical targets form a loop with no final destination",json!({"path":path,"impact":"A canonical loop gives search engines no URL to index; they pick a canonical themselves or index neither page.","recommendation":"Make every page in the loop canonicalize to a single final URL."}))}}else if chained{let mut d=json!({"canonical":can,"targetCanonical":target_can});if id.ends_with("chain"){d["chainResolved"]=json!(!unknown);d["impact"]=json!("Canonical chains dilute the signal and may resolve to a different URL than intended.");d["recommendation"]=json!(format!("Point the canonical directly at {}.",target_can.as_deref().unwrap_or("")));warn(id,"Canonical points to a URL that is itself canonicalized elsewhere",d)}else if unknown{not_measured(id,"Canonical chain leaves the crawled set, so a loop cannot be ruled out",d,"could-not-verify")}else{pass(id,"Canonical chain does not loop",d)}}else if unknown{not_measured(id,if id.ends_with("chain"){"Canonical chain leaves the crawled set, so its end is unknown"}else{"Canonical chain leaves the crawled set, so a loop cannot be ruled out"},json!({"canonical":can}),"could-not-verify")}else{pass(id,if id.ends_with("chain"){"No further canonical declaration was observed"}else{"No loop was observed in the canonical declarations"},json!({"canonical":can}))});
    }
    let own = json!({"url":url,"html":c.html});
    let annotations = page_hreflang(c, &own);
    for id in [
        "crawl-hreflang-to-noindex",
        "crawl-hreflang-to-disallowed",
        "crawl-hreflang-reciprocity",
    ] {
        if annotations.is_empty() {
            o.push(not_measured(
                id,
                "No HTML hreflang targets to check on this page",
                Value::Null,
                "not-applicable",
            ));
            continue;
        }
        if c.peer_count() == 0 {
            o.push(not_measured(id,if id.ends_with("reciprocity"){"Checking hreflang return tags needs per-page crawl state - run with --crawl to build it"}else{"Checking hreflang targets needs per-page crawl state - run with --crawl to build it"},Value::Null,"needs-crawl"));
            continue;
        }
        let mut flagged = Vec::new();
        let mut unknown = 0;
        for (code, u) in &annotations {
            let bad = if id.ends_with("disallowed") {
                target_robots_permission(c, u).map(|allowed| !allowed)
            } else {
                find_page(c, u)
                    .filter(page_response_is_observed)
                    .and_then(|page| {
                        if id.ends_with("noindex") {
                            observed_peer_noindex(c, &page)
                        } else {
                            c.peer_has_nonblank_html(&page).then(|| {
                                !page_hreflang(c, &page)
                                    .iter()
                                    .any(|(_, target)| same_resource(target, url))
                            })
                        }
                    })
            };
            match bad {
                None => unknown += 1,
                Some(true) => flagged.push(if id.ends_with("reciprocity") {
                    json!({"code":code,"target":u})
                } else {
                    json!({"code":code,"url":u})
                }),
                Some(false) => (),
            }
        }
        if unknown == annotations.len() {
            o.push(not_measured(id,match id{"crawl-hreflang-to-noindex"=>"None of the hreflang targets were crawled, so their robots state is unknown","crawl-hreflang-to-disallowed"=>"None of the hreflang targets were crawled, so their robots.txt state is unknown",_=>"None of the hreflang targets were crawled, so their return tags cannot be checked"},json!({"hreflangCount":annotations.len()}),"could-not-verify"));
            continue;
        }
        let mut d = json!({"hreflangCount":annotations.len(),"uncheckedTargets":unknown});
        if unknown != 0 && flagged.is_empty() {
            o.push(not_measured(
                id,
                "Could not verify every hreflang target",
                d,
                "could-not-verify",
            ));
            continue;
        }
        o.push(if flagged.is_empty(){pass(id,match id{"crawl-hreflang-to-noindex"=>"No hreflang annotation points to a noindex URL","crawl-hreflang-to-disallowed"=>"No hreflang annotation points to a disallowed URL",_=>"All crawled hreflang targets annotate this page in return"},d)}else if id.ends_with("reciprocity"){d["missingReturn"]=json!(flagged.iter().take(10).collect::<Vec<_>>());d["recommendation"]=json!("Add reciprocal hreflang annotations on the target pages pointing back at this URL.");warn(id,format!("{} hreflang target(s) do not annotate this page in return",flagged.len()),d)}else{d["flagged"]=json!(flagged.iter().take(10).collect::<Vec<_>>());d["impact"]=json!(if id.ends_with("noindex"){"Hreflang asks search engines to serve a URL that asks not to be indexed, so the localized cluster can break down."}else{"Crawlers are told not to fetch the hreflang target, so the return annotation there cannot be confirmed and the cluster may be ignored."});d["recommendation"]=json!(if id.ends_with("noindex"){"Remove noindex from the hreflang targets, or drop the annotations pointing at them."}else{"Remove the robots.txt disallow for the hreflang targets, or drop the annotations pointing at them."});fail(id,format!("{} hreflang annotation(s) point to {} URL(s)",flagged.len(),if id.ends_with("noindex"){"noindex"}else{"robots.txt-disallowed"}),d)});
    }
    cross_incoming(c, links, o);
    canonical_forms(c, o);
}
fn index_incoming_hreflang(c: &Context) -> GraphStore {
    GraphStore::build(|db| {
        db.execute_batch(
            "CREATE TABLE annotations(target TEXT,page INTEGER,source TEXT,code TEXT);
            CREATE INDEX incoming ON annotations(target); CREATE INDEX by_code ON annotations(target,code);",
        )?;
        let mut insert = db.prepare("INSERT INTO annotations VALUES(?1,?2,?3,?4)")?;
        for (ordinal, page) in c.peer_rows().enumerate() {
            if page_is_observed(c, &page) {
                let source = page["url"].as_str().unwrap_or("");
                let own = resource_key(source);
                for (code, target) in page_hreflang(c, &page) {
                    let target = resource_key(&target);
                    if target != own {
                        insert.execute(params![target, ordinal, source, code])?;
                    }
                }
            }
        }
        Ok(())
    })
}

fn cross_incoming(c: &Context, links: &CrawlLinks, o: &mut Vec<Value>) {
    let url = c.url.as_str();
    let fallback;
    let indexed = if let Some(cache) = c.crawl_links.as_ref().filter(|cache| cache.matches(c)) {
        cache
            .incoming_hreflang
            .get_or_init(|| index_incoming_hreflang(c))
    } else {
        fallback = index_incoming_hreflang(c);
        &fallback
    };
    let mut referring = Vec::new();
    let mut referring_count = 0;
    let key = resource_key(url);
    let id = "crawl-hreflang-incoming-conflict";
    let (codes, single_code, single_sources) = indexed.read(|db| {
        let mut last = None;
        let mut query = db
            .prepare_cached("SELECT page,source FROM annotations WHERE target=?1 ORDER BY rowid")?;
        let mut rows = query.query([&key])?;
        while let Some(row) = rows.next()? {
            let page = row.get::<_, usize>(0)?;
            if last != Some(page) {
                last = Some(page);
                referring_count += 1;
                if referring.len() < 10 {
                    referring.push(row.get::<_, String>(1)?);
                }
            }
        }
        // Keep first-seen order and distinct source samples. Only one code's
        // samples and the possible single-code result remain live.
        let mut groups = db.prepare_cached(
            "SELECT code FROM annotations WHERE target=?1 AND code<>'x-default'
             GROUP BY code ORDER BY min(rowid)",
        )?;
        let mut by_code = db.prepare_cached(
            "SELECT source FROM annotations WHERE target=?1 AND code=?2 ORDER BY rowid",
        )?;
        let mut rows = groups.query([&key])?;
        let mut conflicts = crate::peers::evidence::Evidence::new(c);
        let mut first = None;
        while let Some(row) = rows.next()? {
            let code = row.get_ref(0)?.as_str()?;
            let mut matching = by_code.query(params![key, code])?;
            let mut sources = Vec::<String>::new();
            while let Some(r) = matching.next()? {
                let source = r.get_ref(0)?.as_str()?;
                if !sources.iter().any(|s| s == source) {
                    sources.push(source.to_string());
                    if sources.len() == 10 {
                        break;
                    }
                }
            }
            conflicts
                .object(&json!({"hreflang":code,"sources":&sources[..sources.len().min(5)]}))?;
            if first.is_none() {
                first = Some((code.to_string(), sources));
            }
        }
        let (code, sources) = first.unwrap_or_default();
        Ok((conflicts.finish(id, "", 0)?, code, sources))
    });
    o.push(if c.peer_count() == 0 {
        not_measured(id, "Comparing incoming hreflang annotations needs per-page crawl state - run with --crawl to build it", Value::Null, "needs-crawl")
    } else if codes.count == 0 {
        pass(id,"No other crawled page annotates this URL with hreflang",json!({"incomingCodes":[]}))
    } else if codes.count == 1 {
        pass(id, format!("Incoming hreflang annotations agree: this URL is \"{}\"",single_code), json!({"incomingCodes":[single_code],"sources":single_sources}))
    } else {
        fail(id, format!("Other pages annotate this URL with {} different hreflang codes", codes.count), json!({
            "conflicts":codes.data,
            "impact":"Search engines receive contradictory signals about which language/region version this URL is, and may ignore the hreflang cluster entirely.",
            "recommendation":"Make every page in the hreflang cluster annotate each member URL with the same single language/region code."
        }))
    });
    let id = "crawl-hreflang-disallowed-target";
    o.push(if c.peer_count()==0 {
        not_measured(id,"Checking incoming hreflang needs per-page crawl state - run with --crawl to build it",Value::Null,"needs-crawl")
    } else if find_page(c, url).is_none() || target_robots_permission(c, url).is_none() {
        not_measured(id,"The robots.txt state for this page is unknown",json!({"referringCount":referring_count}),"could-not-verify")
    } else if target_robots_permission(c, url) == Some(true) {
        pass(id,"Page is not disallowed by robots.txt",Value::Null)
    } else if referring.is_empty() {
        pass(id,"Page is disallowed but no crawled page points hreflang annotations at it",Value::Null)
    } else {
        fail(id,format!("Page is disallowed by robots.txt but {} crawled page(s) point hreflang annotations at it",referring_count),json!({
            "referringPages":referring,"referringCount":referring_count,
            "impact":"Googlebot cannot fetch this page to verify its hreflang return tags.",
            "recommendation":"Remove the robots.txt disallow for this URL, or remove the hreflang annotations pointing at it."
        }))
    });
    let id = "crawl-pagination-isolated";
    let label = pagination_label(c).or_else(|| {
        if c.attr("link[rel=next]", "href").is_some() || c.attr("link[rel=prev]", "href").is_some()
        {
            Some("rel=\"next\"/\"prev\"".into())
        } else {
            None
        }
    });
    let inbound = links.count(url);
    let entry = c
        .peer_at(0)
        .as_ref()
        .and_then(|p| p["url"].as_str())
        .is_some_and(|u| same_resource(u, url));
    o.push(if c.peer_count()==0{not_measured(id,"Counting incoming links needs the site-wide crawl graph - run with --crawl to build it",Value::Null,"needs-crawl")}else if let Some(label)=label{if entry{pass(id,"Crawl entry point",json!({"isPaginated":true,"matchedPattern":label}))}else if let Some((message, reason))=orphan_url_ineligibility(c){not_measured(id,message,json!({"isPaginated":true,"matchedPattern":label}),reason)}else if inbound==0{fail(id,format!("Paginated URL ({label}) has no incoming internal links"),json!({"isPaginated":true,"matchedPattern":label,"inboundLinkCount":0,"impact":"Without anchor links, crawlers may never reach this page and it receives no internal link equity.","recommendation":"Link to the pagination series from ordinary anchors (e.g. a pager in the body), not only rel=\"next\"/\"prev\" tags."}))}else{pass(id,format!("Paginated URL has {} incoming internal link(s)",inbound),json!({"isPaginated":true,"matchedPattern":label,"inboundLinkCount":inbound}))}}else{pass(id,"Page does not appear to be paginated",json!({"isPaginated":false}))});
    o.push(isolated_result(c, links));
}
fn page_nofollow(c: &Context, p: &Value) -> bool {
    page_restricts_indexing(c, p, "nofollow")
}
fn isolated_result(c: &Context, links: &CrawlLinks) -> Value {
    let id = "crawl-isolated-url";
    let url = c.url.as_str();
    if c.peer_count() == 0 || !links.has_discovery {
        return not_measured(
            id,
            "Checking how the URL was discovered needs the crawl's per-URL discovery records - run with --crawl to build them",
            Value::Null,
            "needs-crawl",
        );
    }
    let Some(ref sources) =
        find_page(c, url).and_then(|p| p["discoverySources"].as_array().cloned())
    else {
        return not_measured(
            id,
            "No discovery record for this URL - its reachability cannot be judged",
            json!({"url":url}),
            "could-not-verify",
        );
    };
    let entry = c
        .peer_at(0)
        .as_ref()
        .and_then(|p| p["url"].as_str())
        .is_some_and(|u| norm(u) == norm(url));
    if has_source(sources, "entry") || entry {
        return pass(id, "Crawl entry point", json!({"discoverySources":sources}));
    }
    if let Some((message, reason)) = orphan_url_ineligibility(c) {
        return not_measured(
            id,
            message,
            json!({"url":url,"discoverySources":sources}),
            reason,
        );
    }
    if !has_link_source(sources) {
        let via: Vec<_> = [
            ("canonical", "a canonical tag"),
            ("redirect", "a redirect"),
            ("sitemap", "the XML sitemap"),
        ]
        .iter()
        .filter(|(s, _)| has_source(sources, s))
        .map(|(_, s)| *s)
        .collect();
        return fail(
            id,
            format!(
                "URL is isolated: it can only be found via {}",
                if via.is_empty() {
                    "non-link sources".into()
                } else {
                    via.join(" and ")
                }
            ),
            json!({"isolationKind":"no-inbound-links","discoverySources":sources,"foundVia":via,"impact":"Without internal anchor links, search engines may never discover this page, and it receives no internal link equity.","recommendation":"Link to this page from ordinary anchors on relevant, indexable pages; do not rely on canonicals, redirects or the sitemap for discovery."}),
        );
    }
    let (total,all_noindex,all_isolated)=links.db.read(|db|{
        let mut stmt=db.prepare_cached("SELECT src, coalesce(done,0) FROM links LEFT JOIN candidates ON key=url WHERE dst=?1 ORDER BY links.rowid")?;
        let mut rows=stmt.query([resource_key(url)])?;
        let (mut count,mut noindex,mut isolated)=(0usize,true,true);
        while let Some(row)=rows.next()?{
            count+=1;
            let u=row.get_ref(0)?.as_str()?;
            noindex=noindex && find_page(c,u).is_some_and(|p|page_ni(c,&p) && !page_nofollow(c,&p));
            isolated=isolated && row.get::<_,bool>(1)?;
        }
        Ok((count,noindex,isolated))
    });
    if total == 0 {
        return not_measured(
            id,
            "Discovery records show an inbound link but the link graph has none - the records disagree",
            json!({"discoverySources":sources}),
            "could-not-verify",
        );
    }
    let linkers = || {
        let Some(peers) = c.peers.as_ref().filter(|_| total > 128) else {
            let list = links.inbound(url);
            return (list.iter().take(3).cloned().collect(), json!(list));
        };
        let key = resource_key(url);
        let samples = links.db.read(|db| {
            let staged = peers.has_linkers(&key)?;
            let mut stmt = db.prepare("SELECT src FROM links WHERE dst=?1 ORDER BY rowid")?;
            let mut rows = stmt.query([&key])?;
            let mut first = Vec::new();
            while let Some(row) = rows.next()? {
                let source = row.get_ref(0)?.as_str()?;
                if !staged {
                    peers.linker(&key, source)?;
                }
                if first.len() < 3 {
                    first.push(source.to_owned());
                }
            }
            Ok(first)
        });
        (
            samples,
            json!({"_sonjooList":"inbound","own":key,"count":total}),
        )
    };
    if all_noindex {
        let (linkers, evidence) = linkers();
        return fail(
            id,
            format!(
                "URL is only reachable through noindex,follow page(s): {}",
                linkers
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            json!({"isolationKind":"noindex-follow-only","discoverySources":sources,"inboundLinkers":evidence,"impact":"Once the noindex linking pages drop out of the index, search engines lose the only path to this URL.","recommendation":"Link to this page from at least one indexable page so the discovery path survives."}),
        );
    }
    if all_isolated {
        let (linkers, evidence) = linkers();
        return fail(
            id,
            format!(
                "URL is only linked from other isolated URLs: {}",
                linkers
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            json!({"isolationKind":"isolated-linkers-only","discoverySources":sources,"inboundLinkers":evidence,"impact":"The only links to this page come from pages that are themselves unreachable by links, so the whole chain is invisible to link-based discovery.","recommendation":"Link to this page - or to the pages linking to it - from ordinarily linked, indexable content."}),
        );
    }
    pass(
        id,
        "URL is reachable through internal links",
        json!({"discoverySources":sources,"inboundLinkerCount":total}),
    )
}
fn canonical_forms(c: &Context, o: &mut Vec<Value>) {
    o.push(c.crawl_result("crawl-canonical-form-drift", || canonical_forms_site(c)));
}
fn canonical_forms_site(c: &Context) -> Value {
    let id = "crawl-canonical-form-drift";
    if c.peer_count() < 2 {
        return not_measured(
            id,
            "Canonical form comparison needs a crawl of at least two pages — run with --crawl",
            Value::Null,
            "needs-crawl",
        );
    }
    let mut count = 0usize;
    let (mut www, mut apex, mut slash, mut noslash) = (false, false, false, false);
    let issues = crate::rules::site_query(c, |db| {
        db.execute_batch("CREATE TABLE forms(kind TEXT, value TEXT, UNIQUE(kind,value));")?;
        let mut add = db.prepare("INSERT OR IGNORE INTO forms VALUES(?1,?2)")?;
        for u in c
            .peer_rows()
            .filter_map(|page| page_can(c, &page))
            .filter_map(|s| Url::parse(&s).ok())
        {
            count += 1;
            let host = u.host_str().unwrap_or("");
            add.execute(["scheme", u.scheme()])?;
            add.execute(["host", host.strip_prefix("www.").unwrap_or(host)])?;
            www |= host.starts_with("www.");
            apex |= u.host_str().is_some() && !host.starts_with("www.");
            slash |= u.path().len() > 1 && u.path().ends_with('/');
            noslash |= u.path() != "/" && !u.path().ends_with('/');
        }
        let mut issues = crate::peers::evidence::Evidence::new(c);
        // Keep the first occurrence order even for a single very long string.
        for (kind, label, separator) in [
            ("scheme", "schemes ", " and "),
            ("host", "hostnames ", ", "),
        ] {
            if kind == "host" && www && apex {
                issues.push("www and apex hosts")?;
            }
            if db.query_row("SELECT count(*) FROM forms WHERE kind=?1", [kind], |r| {
                r.get::<_, usize>(0)
            })? < 2
            {
                continue;
            }
            issues.push(label)?;
            let mut select = db.prepare("SELECT value FROM forms WHERE kind=?1 ORDER BY rowid")?;
            let mut rows = select.query([kind])?;
            let mut first = true;
            while let Some(row) = rows.next()? {
                if !first {
                    issues.extend(separator)?;
                }
                first = false;
                issues.extend(row.get_ref(0)?.as_str()?)?;
                if kind == "scheme" {
                    issues.extend(":")?;
                }
            }
        }
        if slash && noslash {
            issues.push("trailing-slash and no-trailing-slash paths")?;
        }
        issues.finish(id, "Canonicals disagree on ", usize::MAX)
    });
    if count < 2 {
        return pass(
            id,
            "Fewer than two canonicals to compare",
            json!({"canonicals":count}),
        );
    }
    if issues.count == 0 {
        pass(
            id,
            "Canonicals use one host, scheme, and slash form",
            json!({"canonicals":count}),
        )
    } else {
        warn(
            id,
            issues.message,
            json!({"canonicals":count,"issues":issues.data,"recommendation":"Pick one canonical form — https, one host, and one trailing-slash rule — and use it on every page."}),
        )
    }
}
fn schema_result_types(value: &Value, types: &mut Vec<String>) {
    if let Some(nodes) = value.as_array() {
        for node in nodes {
            schema_result_types(node, types);
        }
        return;
    }
    if let Some(kind) = value["@type"].as_str() {
        types.push(kind.to_owned());
    } else if let Some(kinds) = value["@type"].as_array() {
        types.extend(kinds.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if let Some(graph) = value.get("@graph") {
        schema_result_types(graph, types);
    }
}

fn crawl_misc(c: &Context, o: &mut Vec<Value>) {
    let mut types = Vec::new();
    for value in crate::rules::group2::json_scripts(c).iter().flatten() {
        schema_result_types(value, &mut types);
    }
    let rich: Vec<_> = types
        .iter()
        .filter(|t| {
            [
                "Article",
                "NewsArticle",
                "BlogPosting",
                "Product",
                "Recipe",
                "Event",
                "FAQPage",
                "HowTo",
                "LocalBusiness",
                "Organization",
                "Person",
                "Review",
                "VideoObject",
                "Course",
                "JobPosting",
                "SoftwareApplication",
                "Book",
                "Movie",
                "MusicAlbum",
                "Dataset",
            ]
            .iter()
            .any(|r| {
                *t == r
                    || t.strip_prefix("https://schema.org/")
                        .or_else(|| t.strip_prefix("http://schema.org/"))
                        == Some(*r)
            })
        })
        .cloned()
        .collect();
    let ni = noindex(c);
    let mut d = json!({"isNoindexed":ni,"schemaTypes":types,"richResultTypes":rich});
    o.push(if !ni||rich.is_empty(){pass("crawl-schema-noindex-conflict",if ni{"Page is noindexed but has no rich result schema (no conflict)".into()}else if !rich.is_empty(){format!("Page has {} rich result schema type(s) and is indexable",rich.len())}else{"Page has no rich result schema".into()},d)}else{d["impact"]=json!("Search engines cannot display rich results for noindexed pages");d["recommendation"]=json!("Remove noindex to allow rich results, or remove schema markup if page should stay hidden");fail("crawl-schema-noindex-conflict",format!("Page has {} rich result schema type(s) but is blocked from indexing",rich.len()),d)});
    if c.rule_enabled("crawl-pdf-size") {
        let pdfs = unique(
            c.links
                .iter()
                .filter_map(|link| resource_url(&link.href))
                .filter(|url| url.path().to_ascii_lowercase().ends_with(".pdf"))
                .map(|url| url.to_string())
                .collect(),
        );
        let pdfs = &pdfs[..pdfs.len().min(8)];
        let mut oversized = Vec::new();
        let mut checked = 0;
        for u in pdfs {
            let measured = c
                .fetcher
                .request(
                    u,
                    crate::context::RequestOptions {
                        method: "HEAD".into(),
                        read_body: false,
                        retry_rate_limits: false,
                        ..Default::default()
                    },
                )
                .ok()
                .filter(|p| (200..300).contains(&p.status))
                .and_then(|p| p.header("content-length")?.parse::<u64>().ok());
            let Some(bytes) = measured else { continue };
            checked += 1;
            if bytes > 10485760 {
                oversized.push(json!({"url":u,"bytes":bytes}));
            }
        }
        let unmeasured = pdfs.len() - checked;
        o.push(if pdfs.is_empty() {
            pass("crawl-pdf-size", "No PDF links on the page", json!({"pdfs":[]}))
        } else if !oversized.is_empty() {
            let summary = oversized
                .iter()
                .map(|v| {
                    format!(
                        "{} ({:.1} MiB)",
                        v["url"].as_str().unwrap_or(""),
                        v["bytes"].as_u64().unwrap_or(0) as f64 / 1048576.
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            warn("crawl-pdf-size",format!("Linked PDF over 10 MiB: {summary}"),json!({"oversized":oversized,"checked":checked,"unmeasuredCount":unmeasured,"recommendation":"Compress the PDF or split it. Files over 10 MiB are slow to download and to crawl."}))
        } else if unmeasured > 0 {
            not_measured(
                "crawl-pdf-size",
                format!("Size could not be verified for {unmeasured} linked PDF(s)"),
                json!({"checked":checked,"unmeasuredCount":unmeasured}),
                "could-not-verify",
            )
        } else {
            pass("crawl-pdf-size","Checked linked PDFs are within 10 MiB",json!({"checked":checked}))
        });
    }
    if c.rule_enabled("crawl-canonical-redirect") {
        o.push(canonical_redirect(c));
    }
}

fn canonical_redirect(c: &Context) -> Value {
    const ID: &str = "crawl-canonical-redirect";
    let Some(href) = canonical(c) else {
        return warn(ID, "No canonical tag found", json!({"hasCanonical":false}));
    };
    let response_url = c.document_url();
    let html_base = html_canonical_base(&c.document, Cow::Borrowed(&response_url));
    let Ok(target) = html_base.join(&href) else {
        return fail(
            ID,
            "Canonical URL is malformed",
            json!({"canonical":href,"error":"Could not parse URL"}),
        );
    };
    let same = norm(target.as_str()) == norm(response_url.as_str());
    let mut details =
        json!({"canonical":target.as_str(),"currentUrl":c.url.as_str(),"isSelfReferencing":same});
    // A direct public GET already verified this exact canonical. The looser
    // display comparison above folds path case and trailing slashes.
    let (status, chain, final_url) = if target == c.url
        && c.status == 200
        && matches!(c.redirect_chain.as_slice(), [hop]
            if hop["url"] == target.as_str() && hop["statusCode"] == 200)
        && !c.private_response()
        && c.header("vary").is_none()
        && c.fetcher.network_evidence().is_none()
    {
        (c.status, Vec::new(), target)
    } else {
        let Ok(page) = c.fetch_url(target.as_str()) else {
            details["error"] = json!("network");
            return not_measured(
                ID,
                "Could not verify canonical URL: network",
                details,
                "could-not-verify",
            );
        };
        (page.status, page.redirect_chain, page.url)
    };
    let mut hops = chain.iter().filter_map(|hop| {
        hop["statusCode"]
            .as_u64()
            .filter(|status| matches!(status, 301 | 302 | 303 | 307 | 308))
    });
    let first_redirect = hops.next();
    let count = usize::from(first_redirect.is_some()) + hops.count();
    details["redirects"] = json!(count > 0);
    details["statusCode"] = json!(first_redirect.unwrap_or(u64::from(status)));
    details["chainLength"] = json!(count);
    if count > 0 {
        details["finalUrl"] = json!(final_url.as_str());
    }
    if status >= 400 {
        if count > 0 {
            details["finalStatusCode"] = json!(status);
        }
        details["impact"] = json!("Canonical pointing to an error page");
        details["recommendation"] = json!("Update canonical to point to a valid URL");
        return fail(
            ID,
            format!("Canonical URL returns HTTP {}", status),
            details,
        );
    }
    if count == 0 {
        let message = if same {
            "Canonical is self-referencing and does not redirect"
        } else {
            "Canonical URL does not redirect"
        };
        return pass(ID, message, details);
    }
    details["recommendation"] = json!(format!(
        "Update canonical to point directly to {}",
        final_url
    ));
    let message = if count > 1 {
        format!("Canonical URL has {count}-redirect chain")
    } else {
        "Canonical URL redirects to another URL".into()
    };
    if count > 2 {
        details["impact"] = json!(
            "A canonical that redirects sends crawlers through extra hops before the URL you want indexed"
        );
        fail(ID, message, details)
    } else {
        warn(ID, message, details)
    }
}

#[cfg(test)]
mod cross_page_tests;
