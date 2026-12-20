use super::*;

pub(super) fn core(c: &Context, o: &mut Vec<Value>) {
    let document_title = c.document_title();
    let title = document_title.as_deref().unwrap_or_default();
    o.push(if document_title.is_none() {
        fail(
            "core-title-present",
            "No <title> tag found in the document",
            json!({"found":false}),
        )
    } else if title.is_empty() {
        fail(
            "core-title-present",
            "Title tag exists but is empty",
            json!({"found":true,"empty":true}),
        )
    } else {
        pass(
            "core-title-present",
            "Title tag is present",
            json!({"found":true,"title":title}),
        )
    });
    let len = title.graphemes(true).count();
    o.push(if document_title.is_none() {
        fail(
            "core-title-length",
            "No <title> tag found in the document",
            json!({"found":false}),
        )
    } else if title.is_empty() {
        fail(
            "core-title-length",
            "Title tag exists but is empty",
            json!({"found":true,"length":0}),
        )
    } else if crate::context::needs_word_dictionary(title) {
        not_measured(
            "core-title-length",
            "Recorded the title length; the built-in character range is not calibrated for this text",
            json!({"length":len,"title":title}),
            "could-not-verify",
        )
    } else {
        let d = json!({"length":len,"minLength":30,"maxLength":60,"title":title});
        if len < 30 {
            warn(
                "core-title-length",
                format!("Title is too short ({len} characters). Recommended: 30-60 characters"),
                d,
            )
        } else if len > 60 {
            warn(
                "core-title-length",
                format!("Title is too long ({len} characters). Recommended: 30-60 characters"),
                d,
            )
        } else {
            pass(
                "core-title-length",
                format!("Title length is optimal ({len} characters)"),
                d,
            )
        }
    });
    for (id, selector, attribute, missing, empty, present, key) in [
        (
            "core-description-present",
            "meta[name=description]",
            "content",
            "No <meta name=\"description\"> tag found in the document",
            "Meta description tag exists but has no content",
            "Meta description tag is present",
            "description",
        ),
        (
            "core-viewport-present",
            "meta[name=viewport]",
            "content",
            "No <meta name=\"viewport\"> tag found in the document",
            "Viewport meta tag exists but has no content",
            "Viewport meta tag is present",
            "viewport",
        ),
        (
            "core-canonical-present",
            "link[rel=canonical]",
            "href",
            "No <link rel=\"canonical\"> tag found in the document",
            "Canonical link tag exists but has no href",
            "Canonical URL tag is present",
            "canonicalUrl",
        ),
    ] {
        let value = c
            .attr(selector, attribute)
            .unwrap_or_default()
            .trim()
            .to_string();
        o.push(if c.count(selector) == 0 {
            fail(id, missing, json!({"found":false}))
        } else if value.is_empty() {
            fail(id, empty, json!({"found":true,"empty":true}))
        } else {
            let mut d = json!({"found":true});
            d[key] = json!(value);
            pass(id, present, d)
        });
    }
    let description = c
        .attr("meta[name=description]", "content")
        .unwrap_or_default()
        .trim()
        .to_string();
    let dl = description.graphemes(true).count();
    let options = crate::config::read_rule_options(c, "core-description-length");
    let min = options["min_length"].as_f64().unwrap_or(120.);
    let max = options["max_length"].as_f64().unwrap_or(160.);
    o.push(if !c.has("meta[name=description]") {warn("core-description-length","No <meta name=\"description\"> tag found in the document",json!({"found":false}))}else if description.is_empty(){warn("core-description-length","Meta description tag exists but has no content",json!({"found":true,"length":0}))}else if min == 120. && max == 160. && crate::context::needs_word_dictionary(&description) {
        not_measured("core-description-length",
            "Recorded the description length; the built-in character range is not calibrated for this text",
            json!({"length":dl,"description":description}), "could-not-verify")
    }else{let d=json!({"length":dl,"minLength":options["min_length"],"maxLength":options["max_length"],"description":description});if (dl as f64)<min{warn("core-description-length",format!("Meta description is too short ({dl} characters). Recommended: {min}-{max} characters"),d)}else if dl as f64>max{warn("core-description-length",format!("Meta description is too long ({dl} characters). Recommended: {min}-{max} characters"),d)}else{pass("core-description-length",format!("Meta description length is optimal ({dl} characters)"),d)}});
    let h1s: Vec<_> = c.select("h1").iter().map(txt).collect();
    let n = h1s.len();
    let h1 = h1s.first().cloned().unwrap_or_default();
    o.push(if n == 0 {
        fail(
            "core-h1-present",
            "No <h1> tag found in the document",
            json!({"found":false,"count":0}),
        )
    } else if h1.is_empty() {
        fail(
            "core-h1-present",
            "H1 tag exists but is empty",
            json!({"found":true,"empty":true,"count":n}),
        )
    } else {
        pass(
            "core-h1-present",
            "H1 tag is present",
            json!({"found":true,"count":n,"text":h1}),
        )
    });
    o.push(if n == 0 {
        fail(
            "core-h1-single",
            "No <h1> tag found in the document",
            json!({"count":0}),
        )
    } else if n > 1 {
        warn(
            "core-h1-single",
            format!(
                "Multiple <h1> tags found ({n}). Best practice is to have only one <h1> per page"
            ),
            json!({"count":n,"texts":h1s}),
        )
    } else {
        pass(
            "core-h1-single",
            "Document has exactly one <h1> tag",
            json!({"count":1,"text":h1}),
        )
    });
    let favicon = if c.has("link[rel=icon]") {
        "link[rel=icon]"
    } else {
        "link[rel='shortcut icon']"
    };
    let fh = c
        .attr(favicon, "href")
        .unwrap_or_default()
        .trim()
        .to_string();
    o.push(if c.count(favicon) == 0 {
        fail(
            "core-favicon-present",
            "No favicon link tag found in the document",
            json!({"found":false}),
        )
    } else if fh.is_empty() {
        fail(
            "core-favicon-present",
            "Favicon link tag exists but has no href",
            json!({"found":true,"empty":true}),
        )
    } else {
        pass(
            "core-favicon-present",
            "Favicon link tag is present",
            json!({"found":true,"faviconUrl":fh,"rel":c.attr(favicon,"rel")}),
        )
    });
    let can = canonical(c);
    let header_canonicals: Vec<_> = c
        .header("link")
        .into_iter()
        .flat_map(|header| split_link_header(header, ','))
        .filter_map(|link| link_target_for_relation(link, "canonical"))
        .collect();
    let hc = header_canonicals.first().copied();
    let page_url = c.document_url();
    let html_base = html_canonical_base(&c.document, Cow::Borrowed(&page_url));
    let resolved = can
        .as_deref()
        .and_then(|href| http_target(&html_base, href));
    o.push({
        let id = "core-canonical-valid";
        let has_html_canonical = can.is_some() || c.count(HTML_CANONICAL_SELECTOR) > 0;
        let header_target;
        let (source, href, target) = if has_html_canonical {
            ("html", can.as_deref(), resolved.as_ref())
        } else {
            header_target = hc.and_then(|href| http_target(&page_url, href));
            ("header", hc, header_target.as_ref())
        };
        let absolute = href.is_some_and(|href| Url::parse(href)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https")));
        if let Some(target) = target {
            pass(
                id,
                "The declared canonical resolves to an HTTP or HTTPS URL",
                json!({"canonicalUrl":target,"canonicalHref":href,"isAbsolute":absolute,"source":source}),
            )
        } else if has_html_canonical || hc.is_some() {
            fail(
                id,
                "The declared canonical does not resolve to an HTTP or HTTPS URL",
                json!({"found":true,"empty":href.is_none_or(|value| value.trim().is_empty()),"canonicalUrl":href,"canonicalHref":href,"isAbsolute":absolute,"source":source}),
            )
        } else {
            not_measured(id, "No canonical preference declared in the HTML or Link header",
                json!({"found":false}), "not-applicable")
        }
    });
    let mut seen_header_targets = HashSet::new();
    let distinct_header_targets: Vec<_> = header_canonicals
        .iter()
        .filter_map(|href| http_target(&page_url, href))
        .map(String::from)
        .filter(|target| seen_header_targets.insert(target.clone()))
        .collect();
    for id in ["core-canonical-header", "core-canonical-conflicting"] {
        let mut details = json!({"htmlCanonical":can,"headerCanonical":hc});
        let header_check = id == "core-canonical-header";
        if distinct_header_targets.len() > 1 {
            details["headerCanonicalTargets"] = json!(distinct_header_targets);
            details["match"] = json!(false);
            let message = "HTTP Link declares different canonical targets";
            o.push(if header_check {
                warn(id, message, details)
            } else {
                fail(id, message, details)
            });
            continue;
        }
        let finding = match (&can, hc) {
            (Some(html), Some(header)) => {
                let (Some(html_url), Some(header_url)) =
                    (resolved.as_ref(), http_target(&page_url, header))
                else {
                    o.push(not_measured(
                        id,
                        "Could not compare invalid canonical targets",
                        details,
                        "could-not-verify",
                    ));
                    continue;
                };
                let matches = *html_url == header_url;
                details["match"] = json!(matches);
                // Identical relative references can resolve to different URLs.
                let (html, header) = if html == header {
                    (html_url.as_str(), header_url.as_str())
                } else {
                    (html.as_str(), header)
                };
                if matches {
                    let message = if header_check {
                        "HTML canonical and Link header match"
                    } else {
                        "HTML canonical and Link header canonical point to the same URL"
                    };
                    pass(id, message, details)
                } else if header_check {
                    details["recommendation"] = json!(
                        "Use HTML canonical tag exclusively; reserve Link header for non-HTML resources like PDFs"
                    );
                    warn(
                        id,
                        format!(
                            "Canonical mismatch: HTML tag \"{html}\" differs from Link header \"{header}\""
                        ),
                        details,
                    )
                } else {
                    details["recommendation"] = json!(
                        "Remove one canonical source to avoid conflicting signals; prefer the HTML <link rel=\"canonical\"> tag"
                    );
                    fail(
                        id,
                        format!(
                            "Conflicting canonical URLs: HTML tag specifies \"{html}\" but Link header specifies \"{header}\""
                        ),
                        details,
                    )
                }
            }
            (None, None) if header_check => pass(
                id,
                "No conflicting canonical signals (neither HTML tag nor Link header present)",
                details,
            ),
            _ if header_check => {
                details["source"] = json!(if can.is_some() { "html" } else { "header" });
                pass(id, "Single canonical signal present (no conflict)", details)
            }
            _ => pass(
                id,
                "No conflicting canonical URLs detected (at most one canonical source present)",
                details,
            ),
        };
        o.push(finding);
    }
    let hrefs: Vec<_> = c
        .select(HTML_CANONICAL_SELECTOR)
        .iter()
        .map(|e| e.value().attr("href").unwrap_or("").trim().to_string())
        .collect();
    let distinct = unique(
        hrefs
            .iter()
            .map(|href| declared_canonical_target(&html_base, href))
            .collect(),
    );
    let n = hrefs.len();
    o.push(if n<=1{pass("core-canonical-multiple","At most one canonical element in the HTML",json!({"count":n}))}else if distinct.len()>1{fail("core-canonical-multiple",format!("{n} canonical elements specify different URLs: {}",hrefs.join(", ")),json!({"count":n,"hrefs":hrefs,"match":false,"impact":"Conflicting canonical URLs may cause search engines to ignore the canonical instruction entirely","recommendation":"Keep a single <link rel=\"canonical\"> element pointing at the correct URL"}))}else{warn("core-canonical-multiple",format!("{n} identical canonical elements found (\"{}\")",hrefs[0]),json!({"count":n,"hrefs":hrefs,"match":true,"impact":"Duplicate canonicals are in agreement but make future configuration errors likely","recommendation":"Specify the canonical only once per page"}))});
    let outside: Vec<_> = c
        .select("link[rel~=canonical i]")
        .iter()
        .filter(|e| {
            !e.ancestors()
                .any(|a| scraper::ElementRef::wrap(a).is_some_and(|v| v.value().name() == "head"))
        })
        .map(|e| {
            let s = e.value().attr("href").unwrap_or("").trim();
            if s.is_empty() {
                "(no href)".into()
            } else {
                s.to_string()
            }
        })
        .collect();
    o.push(if outside.is_empty(){pass("core-canonical-outside-head","No canonical element outside the <head>",json!({"outsideHead":0,"declaredCanonical":n != 0}))}else{fail("core-canonical-outside-head",format!("{} canonical element(s) found outside the <head>: {}",outside.len(),outside.join(", ")),json!({"outsideHead":outside.len(),"hrefs":outside,"impact":"Canonical elements outside the <head> are ignored by search engines","recommendation":"Move the <link rel=\"canonical\"> element into the <head>"}))});
    let invalid = unique(
        c.select("link[rel=canonical]")
            .iter()
            .flat_map(|e| {
                e.value()
                    .attrs()
                    .filter(|(k, _)| ["hreflang", "lang", "media", "type"].contains(k))
                    .map(|(k, _)| k.to_string())
            })
            .collect(),
    );
    let extra = unique(
        c.select("link[rel=canonical]")
            .iter()
            .flat_map(|e| {
                e.value()
                    .attrs()
                    .filter(|(k, _)| {
                        !["rel", "href", "hreflang", "lang", "media", "type"].contains(k)
                    })
                    .map(|(k, _)| k.to_string())
            })
            .collect(),
    );
    o.push(if n==0{pass("core-canonical-attributes","No canonical element present",json!({"found":false}))}else if !invalid.is_empty(){fail("core-canonical-attributes",format!("Canonical element carries invalid attribute(s): {}",invalid.join(", ")),json!({"invalidAttributes":invalid,"superfluousAttributes":extra,"impact":"These attributes change the canonical semantics and cause search engines to ignore the annotation","recommendation":"Remove invalid attributes from the canonical element; use alternate annotations (e.g. hreflang links) where appropriate"}))}else if !extra.is_empty(){warn("core-canonical-attributes",format!("Canonical element carries superfluous attribute(s): {}",extra.join(", ")),json!({"superfluousAttributes":extra,"impact":"Attributes other than rel and href are ignored on canonical elements","recommendation":"Simplify the canonical element to only rel and href attributes"}))}else{pass("core-canonical-attributes","Canonical element carries only rel and href attributes",json!({"found":true}))});
    for id in [
        "core-canonical-http-mismatch",
        "core-canonical-loop",
        "core-canonical-to-homepage",
        "core-canonical-to-noindex",
        "core-canonical-external",
    ] {
        let result = if can.is_none() {
            match id {
                "core-canonical-http-mismatch" => pass(
                    id,
                    "No canonical tag present; skipping protocol check",
                    json!({"canonicalFound":false}),
                ),
                "core-canonical-loop" => pass(
                    id,
                    "No canonical tag present; no loop risk",
                    json!({"canonicalFound":false}),
                ),
                "core-canonical-to-homepage" => pass(
                    id,
                    "No canonical tag present; skipping homepage check",
                    json!({"canonicalFound":false}),
                ),
                "core-canonical-to-noindex" => pass(
                    id,
                    "No canonical tag present; no noindex conflict possible",
                    json!({"canonicalFound":false,"hasNoindex":noindex(c)}),
                ),
                _ => pass(id, "No canonical tag declared", json!({"found":false})),
            }
        } else if let Some(u) = &resolved {
            let same = same_page(&page_url, u);
            let url = page_url.as_str();
            match id {
                "core-canonical-http-mismatch" => {
                    let pp = format!("{}:", page_url.scheme());
                    let cp = format!("{}:", u.scheme());
                    let mut d =
                        json!({"pageProtocol":pp,"canonicalProtocol":cp,"canonicalUrl":u.as_str()});
                    if pp == cp {
                        pass(
                            id,
                            format!(
                                "Page and canonical use the same protocol ({})",
                                page_url.scheme()
                            ),
                            d,
                        )
                    } else if page_url.scheme() == "http" {
                        d["pageUrl"] = json!(url);
                        d["isDowngrade"] = json!(false);
                        pass(id, "The HTTP page declares an HTTPS canonical", d)
                    } else {
                        d["pageUrl"] = json!(url);
                        d["isDowngrade"] = json!(true);
                        d["recommendation"] = json!(
                            "Update canonical to use HTTPS to match the page protocol and avoid indexing the insecure version"
                        );
                        fail(
                            id,
                            format!(
                                "Protocol mismatch: page is {} but canonical points to {} (\"{}\")",
                                page_url.scheme().to_uppercase(),
                                u.scheme().to_uppercase(),
                                u
                            ),
                            d,
                        )
                    }
                }
                "core-canonical-loop" => {
                    let mut d =
                        json!({"pageUrl":url,"canonicalUrl":u.as_str(),"selfReferencing":same});
                    if same {
                        pass(id, "Canonical is self-referencing (best practice)", d)
                    } else {
                        d["recommendation"] = json!(
                            "Ensure the canonical target page does not point back to this page, which would create a loop that confuses search engines"
                        );
                        warn(
                            id,
                            format!(
                                "Canonical points to a different URL (\"{u}\"); verify the target does not canonicalize back to this page"
                            ),
                            d,
                        )
                    }
                }
                "core-canonical-to-homepage" => {
                    let pp = page_url.path();
                    let cp = u.path();
                    let is_home = pp == "/" && page_url.query().is_none();
                    let points_home =
                        cp == "/" && u.query().is_none() && u.authority() == page_url.authority();
                    if is_home {
                        pass(
                            id,
                            "Page is the homepage; canonical to homepage is expected",
                            json!({"pageUrl":url,"pagePath":pp}),
                        )
                    } else if points_home {
                        fail(
                            id,
                            format!(
                                "Non-homepage page canonicalizes to homepage: canonical is \"{}\" but page path is \"{}\"",
                                can.as_deref().unwrap_or(""),
                                page_url.path()
                            ),
                            json!({"canonicalUrl":u.as_str(),"canonicalPath":cp,"pageUrl":url,"pagePath":page_url.path(),"recommendation":"Set the canonical URL to the current page URL (self-referencing canonical) unless this is an intentional redirect"}),
                        )
                    } else {
                        pass(
                            id,
                            "Canonical URL does not point to the homepage",
                            json!({"canonicalUrl":u.as_str(),"canonicalPath":cp,"pagePath":page_url.path()}),
                        )
                    }
                }
                "core-canonical-to-noindex" => {
                    let ni = noindex(c);
                    let mut d =
                        json!({"canonicalUrl":u.as_str(),"hasNoindex":ni,"selfReferencing":same});
                    if !ni {
                        pass(
                            id,
                            "No noindex directive found; no conflict with canonical",
                            d,
                        )
                    } else if same {
                        pass(
                            id,
                            "Page has noindex with self-referencing canonical; no conflicting signals",
                            d,
                        )
                    } else {
                        d["pageUrl"] = json!(url);
                        d["recommendation"] = json!(
                            "Remove the noindex directive to let the canonical signal work, or remove the canonical and keep noindex if the page should not be indexed"
                        );
                        warn(
                            id,
                            format!(
                                "Page has both noindex and a canonical pointing to \"{u}\" (conflicting signals)"
                            ),
                            d,
                        )
                    }
                }
                _ => {
                    if u.authority() != page_url.authority() {
                        pass(
                            id,
                            format!("Canonical points to an external host: {}", u.authority()),
                            json!({"found":true,"external":true,"canonicalUrl":u.as_str(),"canonicalHost":u.authority(),"pageHost":page_url.authority(),"note":"Cross-domain canonicals are legitimate for syndicated or consolidated content - verify the target is intentional, as this page cedes its ranking signals to the other host."}),
                        )
                    } else {
                        pass(
                            id,
                            "Canonical points to a URL on the same host",
                            json!({"found":true,"external":false,"canonicalUrl":u.as_str()}),
                        )
                    }
                }
            }
        } else {
            not_measured(
                id,
                "Canonical URL could not be resolved to an HTTP or HTTPS target",
                json!({"canonicalHref":can}),
                "could-not-verify",
            )
        };
        o.push(result);
    }
    let mut declared = Vec::new();
    if let Some(e) = c.attr("link[rel=canonical]", "href") {
        declared.push(json!({"source":"element","href":e.trim()}));
    }
    if let Some(href) = hc {
        declared.push(json!({"source":"header","href":declared_canonical_target(&page_url, href)}));
    }
    let fragments: Vec<_> = declared
        .iter()
        .filter(|d| d["href"].as_str().is_some_and(|s| s.contains('#')))
        .cloned()
        .collect();
    o.push(if declared.is_empty(){not_measured("core-canonical-fragment","No canonical declared",Value::Null,"not-applicable")}else if fragments.is_empty(){pass("core-canonical-fragment","The canonical URL has no fragment",json!({"canonical":declared}))}else{let h=fragments[0]["href"].as_str().unwrap();let bare=h.split('#').next().filter(|s|!s.is_empty()).unwrap_or("(the page itself)");let prefix=if h.contains("#!"){format!("The canonical uses a hash-bang URL ({h}); search engines ignore the fragment, so it points at {bare}")}else{format!("The canonical has a fragment ({h}); search engines ignore it, so it points at {bare}")};warn("core-canonical-fragment",prefix,json!({"canonical":fragments,"resolvesTo":bare,"recommendation":"Use a canonical URL without #: give each piece of content its own path."}))});
    o.push(title_unique(c, title));
    robots(c, o);
}

fn flags(s: &str) -> Value {
    let t = crate::engine::robots_directive_tokens(s);
    let has = |x: &str| t.iter().any(|s| s == x);
    json!({"noindex":has("noindex")||has("none"),"index":has("index")||has("all"),"nofollow":has("nofollow")||has("none"),"follow":has("follow")||has("all")})
}
pub(super) fn robots(c: &Context, o: &mut Vec<Value>) {
    let mut all = Vec::new();
    let mut issues: Vec<String> = Vec::new();
    let restrictive = [
        "noindex",
        "nofollow",
        "noarchive",
        "nosnippet",
        "noimageindex",
        "none",
    ];
    for bot in ["robots", "googlebot", "bingbot"] {
        for e in c.select(&format!("meta[name={bot} i]")) {
            let content = e.value().attr("content").unwrap_or("");
            let t = crate::engine::robots_directive_tokens(content);
            for d in &t {
                if restrictive.contains(&d.as_str()) {
                    issues.push(format!("{bot}: \"{d}\""))
                }
            }
            all.push(
                json!({"source":format!("meta[name=\"{bot}\"]"),"directives":tokens(content)}),
            );
        }
    }
    let header = c.header("x-robots-tag").unwrap_or("");
    if !header.is_empty() {
        let t = robots_header_values(header)
            .flat_map(|(_, value)| crate::engine::robots_directive_tokens(value))
            .collect::<Vec<_>>();
        for d in &t {
            if restrictive.contains(&d.as_str()) {
                issues.push(format!("X-Robots-Tag: \"{d}\""))
            }
        }
        all.push(json!({"source":"X-Robots-Tag header","directives":tokens(header)}));
    }
    o.push(if !issues.is_empty(){warn("core-robots-meta",format!("Restrictive indexing directives found: {}",issues.join(", ")),json!({"issues":issues,"allDirectives":all,"impact":"These directives may limit search visibility or prevent indexation","recommendation":"Remove restrictive directives unless intentionally blocking search engines"}))}else if all.is_empty(){pass("core-robots-meta","No robots meta tag found (default: index, follow)",json!({"allDirectives":[],"defaultBehavior":"index, follow"}))}else{pass("core-robots-meta","Robots directives allow indexing",json!({"allDirectives":all}))});
    let mut directives = Vec::new();
    let mut snippets = Vec::new();
    for (bot, label) in [("robots", "Meta robots"), ("googlebot", "Meta googlebot")] {
        for e in c.select(&format!("meta[name={bot} i]")) {
            let s = e.value().attr("content").unwrap_or("").to_lowercase();
            directives.push(if bot == "robots" {
                s.clone()
            } else {
                format!("googlebot: {s}")
            });
            collect_snippet_restrictions(&s, label, &mut snippets);
        }
    }
    if !header.is_empty() {
        directives.push(format!("X-Robots-Tag: {header}"));
        if let Some((_, applicable)) = google_sources(c)
            .into_iter()
            .find(|(source, _)| source == "header")
        {
            collect_snippet_restrictions(&applicable, "X-Robots-Tag header", &mut snippets);
        }
    }
    o.push(if snippets.is_empty(){pass("core-nosnippet","Page allows search engine snippets",json!({"directives":if directives.is_empty(){vec!["none found".into()]}else{directives}}))}else{warn("core-nosnippet",format!("Page blocks search snippets: {}",snippets.join("; ")),json!({"issues":snippets,"directives":directives,"impact":"The result shows no text summary under its title, which usually costs clicks","recommendation":"Remove nosnippet directive unless specifically needed for sensitive content (login, legal pages)"}))});
    let hd: Vec<_> = c
        .select("meta[name=robots i]")
        .iter()
        .map(|e| flags(e.value().attr("content").unwrap_or("")))
        .collect();
    let hh = if header.is_empty() {
        Value::Null
    } else {
        flags(
            &robots_header_values(header)
                .filter_map(|(agent, value)| agent.is_none().then_some(value))
                .collect::<Vec<_>>()
                .join(","),
        )
    };
    // A named crawler can intentionally have a different policy. Only compare
    // directives within the same scope, restarting scope on each HTTP field.
    let mut declarations = Vec::new();
    for (n, e) in c.select("meta[name][content]").into_iter().enumerate() {
        let name = e.value().attr("name").unwrap_or("").to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "robots" | "googlebot" | "bingbot" | "slurp" | "msnbot"
        ) {
            let value = e.value().attr("content").unwrap_or("");
            declarations.push(json!({"source":"meta","index":n+1,"name":name,"scope":if name=="robots" {"*"}else{&name},"value":value,"flags":flags(value)}));
        }
    }
    for (n, line) in header.lines().enumerate() {
        for (agent, value) in robots_header_values(line) {
            declarations.push(json!({"source":"X-Robots-Tag","index":n+1,"scope":agent.unwrap_or("*").to_ascii_lowercase(),"value":value,"flags":flags(value)}));
        }
    }
    let mut scopes = std::collections::BTreeMap::new();
    for d in &declarations {
        let counts = scopes
            .entry(d["scope"].as_str().unwrap_or("*"))
            .or_insert([0usize; 4]);
        for (i, key) in ["noindex", "index", "nofollow", "follow"]
            .iter()
            .enumerate()
        {
            counts[i] += usize::from(d["flags"][*key] == true);
        }
    }
    let mut mismatches = Vec::new();
    let mut duplicates = Vec::new();
    for (scope, counts) in scopes {
        for (key, i) in [("noindex", 0), ("nofollow", 2)] {
            if counts[i] > 0 && counts[i + 1] > 0 {
                mismatches.push(if scope == "*" {
                    key.to_string()
                } else {
                    format!("{scope}: {key}")
                });
            } else if counts[i] > 1 {
                duplicates.push(format!("{key} declared in {} locations", counts[i]));
            }
        }
    }
    let id = "core-robots-directive-mismatch";
    let mut details = json!({"htmlDeclarations":hd,"header":hh,"sources":declarations});
    o.push(if declarations.is_empty(){
        pass(id,"No robots directives declared in HTML or HTTP header",json!({"htmlDeclarations":0,"header":null}))
    }else if !mismatches.is_empty(){
        details["mismatches"]=json!(mismatches);
        details["recommendation"]=json!("Align conflicting values for each crawler. A restrictive directive may prevent indexing or following.");
        fail(id,format!("Conflicting robots directives for the same crawler scope: {}",mismatches.join(", ")),details)
    }else if !duplicates.is_empty(){
        details["duplicates"]=json!(duplicates);
        details["recommendation"]=json!("Declare each robots directive once per scope.");
        warn(id,format!("Robots directives declared multiple times: {}",duplicates.join("; ")),details)
    }else{
        pass(id,"Robots directives are consistent within each crawler scope",details)
    });
    let mut sources = Vec::new();
    for e in c.select("meta[name]") {
        let name = e.value().attr("name").unwrap_or("").to_lowercase();
        if ["robots", "googlebot", "bingbot", "slurp", "msnbot"].contains(&name.as_str()) {
            sources.push((
                format!("<meta name=\"{name}\">"),
                e.value().attr("content").unwrap_or("").to_string(),
            ));
        }
    }
    if !header.is_empty() {
        sources.push(("X-Robots-Tag".into(), header.into()));
    }
    let mut obsolete = Vec::new();
    let mut obs_names = Vec::new();
    for (location, s) in &sources {
        let directives = if location == "X-Robots-Tag" {
            robots_header_values(s)
                .flat_map(|(_, value)| crate::engine::robots_directive_tokens(value))
                .collect()
        } else {
            crate::engine::robots_directive_tokens(s)
        };
        for d in unique(directives) {
            if ["noodp", "noydir"].contains(&d.as_str()) {
                obsolete.push(json!({"directive":d,"where":location}));
                if !obs_names.contains(&d) {
                    obs_names.push(d)
                }
            }
        }
    }
    o.push(if sources.is_empty(){not_measured("core-obsolete-robots-directives","No robots directives on this page",Value::Null,"not-applicable")}else if obsolete.is_empty(){pass("core-obsolete-robots-directives","No obsolete robots directives",json!({"checked":sources.iter().map(|s|s.0.clone()).collect::<Vec<_>>()}))}else{let why:Vec<_>=obs_names.iter().map(|n|format!("{n}: {}",if n=="noodp"{"kept the Open Directory (DMOZ) description out of snippets; DMOZ closed in 2017"}else{"kept the Yahoo! Directory description out of snippets; the directory closed in 2014"})).collect();warn("core-obsolete-robots-directives",format!("{} {} no effect and can be removed",obs_names.join(" and "),if obs_names.len()==1{"has"}else{"have"}),json!({"found":obsolete,"why":why,"recommendation":format!("Remove {} from the robots directives.",obs_names.join(" and "))}))});
    unavailable(c, o);
}
fn collect_snippet_restrictions(content: &str, label: &str, snippets: &mut Vec<String>) {
    if crate::engine::robots_directive_tokens(content)
        .iter()
        .any(|directive| directive == "nosnippet")
    {
        snippets.push(format!("{label} contains \"nosnippet\""));
    }
    for directive in content.split(',') {
        let Some((name, value)) = directive.trim().split_once(':') else {
            continue;
        };
        let value = value.split_whitespace().next().unwrap_or_default();
        if name.trim().eq_ignore_ascii_case("max-snippet") && value.parse::<i32>() == Ok(0) {
            snippets.push(format!(
                "{label} contains \"max-snippet:{value}\" (blocks snippets)"
            ));
        }
    }
}

fn google_sources(c: &Context) -> Vec<(String, String)> {
    let mut sources = Vec::new();
    for e in c.select("meta[name=robots i],meta[name=googlebot i]") {
        sources.push((
            "meta".into(),
            e.value().attr("content").unwrap_or("").to_string(),
        ));
    }
    let applicable = robots_header_values(c.header("x-robots-tag").unwrap_or(""))
        .filter_map(|(agent, value)| {
            agent
                .is_none_or(|name| name.eq_ignore_ascii_case("googlebot"))
                .then_some(value)
        })
        .collect::<Vec<_>>();
    if !applicable.join("").trim().is_empty() {
        sources.push(("header".into(), applicable.join(",")));
    }
    sources
}

pub(crate) fn observed_robots_arguments(c: &Context) -> Vec<String> {
    let directives =
        re(r"(?i)(?:^|[\s,])(max-snippet|max-video-preview|max-image-preview)\s*:\s*([^\s,]+)");
    let mut observed = Vec::new();
    for (_, content) in google_sources(c) {
        for parts in directives.captures_iter(&content) {
            let name = parts[1].to_ascii_lowercase();
            let value = parts[2].to_ascii_lowercase();
            let valid = if name == "max-image-preview" {
                matches!(value.as_str(), "none" | "standard" | "large")
            } else {
                value.parse::<i32>().is_ok_and(|value| value >= -1)
            };
            observed.push(if valid {
                format!("{name}:{value}")
            } else {
                format!("{name} (invalid value)")
            });
        }
        observed.extend(unavailable_values(&content).into_iter().map(|value| {
            parse_unavailable(&value).map_or_else(
                || "unavailable_after (invalid value)".into(),
                |date| format!("unavailable_after:{}", unavailable_stamp(date)),
            )
        }));
    }
    observed
}

pub(super) fn unavailable_values(text: &str) -> Vec<String> {
    let parts: Vec<_> = text.split(',').collect();
    let directive = re(
        r"(?i)^\s*(noindex|nofollow|none|all|index|follow|noarchive|nocache|nosnippet|notranslate|noimageindex|indexifembedded|noodp|noydir|max-snippet|max-image-preview|max-video-preview|unavailable_after)\b",
    );
    let mut i = 0;
    let mut result = Vec::new();
    while i < parts.len() {
        if let Some(m) = re(r"(?i)^\s*unavailable_after\s*:\s*(.*)$").captures(parts[i]) {
            let mut value = m[1].to_string();
            while i + 1 < parts.len() && !directive.is_match(parts[i + 1]) {
                i += 1;
                value.push(',');
                value.push_str(parts[i]);
            }
            result.push(value.trim().into());
        }
        i += 1;
    }
    result
}
pub(super) fn unavailable_stamp(date: jiff::Timestamp) -> String {
    jiff::fmt::temporal::DateTimePrinter::new()
        .timestamp_with_offset_to_string(&date, jiff::tz::Offset::UTC)
}

pub(super) fn parse_unavailable(value: &str) -> Option<jiff::Timestamp> {
    if let Some(d) = date_parse(value) {
        return Some(d);
    }
    if let Ok(d) = jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(value) {
        return Some(d);
    }
    let m=re(r"(?i)^(?:[a-z]+,\s*)?(\d{1,2})[\s-]([a-z]{3})[a-z]*[\s-](\d{2}|\d{4})\s+(\d{1,2}):(\d{2})(?::(\d{2}))?\s*([a-z]{1,4}|[+-]\d{4})?$").captures(value)?;
    let month = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|s| *s == m[2].to_lowercase())? as i8
        + 1;
    let mut year = m[3].parse::<i16>().ok()?;
    if m[3].len() == 2 {
        year += if year < 70 { 2000 } else { 1900 };
    }
    let offset = match m
        .get(7)
        .map(|m| m.as_str().to_uppercase())
        .as_deref()
        .unwrap_or("UTC")
    {
        "UT" | "UTC" | "GMT" | "Z" => 0,
        "EST" => -300,
        "EDT" => -240,
        "CST" => -360,
        "CDT" => -300,
        "MST" => -420,
        "MDT" => -360,
        "PST" => -480,
        "PDT" => -420,
        s => {
            let d = re(r"^([+-])(\d{2})(\d{2})$").captures(s)?;
            let sign = if &d[1] == "-" { -1 } else { 1 };
            sign * (d[2].parse::<i64>().ok()? * 60 + d[3].parse::<i64>().ok()?)
        }
    };
    let date = jiff::civil::DateTime::new(
        year,
        month,
        m[1].parse().ok()?,
        m[4].parse().ok()?,
        m[5].parse().ok()?,
        m.get(6).map_or("0", |m| m.as_str()).parse().ok()?,
        0,
    )
    .ok()?;
    jiff::tz::Offset::UTC
        .to_timestamp(date)
        .ok()?
        .checked_sub(jiff::SignedDuration::from_mins(offset))
        .ok()
}
pub(super) fn unavailable(c: &Context, o: &mut Vec<Value>) {
    let id = "core-unavailable-after";
    let mut declared = Vec::new();
    let mut dates = Vec::new();
    let mut bad = Vec::new();
    for (source, text) in google_sources(c) {
        for value in unavailable_values(&text) {
            declared.push(json!({"source":source,"value":value}));
            if let Some(date) = parse_unavailable(&value) {
                dates.push((date, value));
            } else {
                bad.push(value);
            }
        }
    }
    if declared.is_empty() {
        o.push(not_measured(
            id,
            "No unavailable_after directive on this page",
            Value::Null,
            "not-applicable",
        ));
        return;
    }
    dates.sort_by_key(|d| d.0);
    let mut d = json!({"declared":declared});
    if !bad.is_empty() {
        d["unparseable"] = json!(bad);
    }
    if let Some((date, value)) = dates.first() {
        d["earliest"] = json!(format!("{date:.3}"));
        let now = c
            .now
            .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
            .unwrap_or_else(jiff::Timestamp::now);
        let delta = date.duration_since(now);
        if delta.as_millis() <= 0 {
            d["recommendation"] = json!(
                "Remove the unavailable_after directive if the page should still appear in search results."
            );
            o.push(fail(
                id,
                format!("The Google unavailable_after deadline has passed ({value})"),
                d,
            ));
            return;
        }
        if delta.as_millis() <= 30 * 86400000 {
            let days = (delta.as_millis() as f64 / 86400000.).ceil() as u64;
            o.push(warn(
                id,
                format!("The Google unavailable_after deadline is {days} day(s) away ({value})"),
                d,
            ));
            return;
        }
    }
    if !bad.is_empty() {
        d["recommendation"] = json!(
            "Write the date in RFC 822, RFC 850 or ISO 8601 form, for example 2026-12-31T23:59:59Z."
        );
        o.push(warn(
            id,
            format!("unavailable_after date not understood: {}", bad.join("; ")),
            d,
        ));
    } else if let Some((_, value)) = dates.first() {
        o.push(pass(
            id,
            format!("Google unavailable_after directive specifies {value}"),
            d,
        ));
    }
}
pub(super) fn title_unique(c: &Context, title: &str) -> Value {
    let id = "core-title-unique";
    if title.is_empty() {
        return not_measured(
            id,
            "No title text is available for a uniqueness comparison",
            json!({"title":null,"url":c.url.as_str()}),
            "not-applicable",
        );
    }
    if c.peer_count() == 0 {
        return not_measured(
            id,
            "Title uniqueness needs other pages to compare against - run with --crawl",
            Value::Null,
            "needs-crawl",
        );
    }
    let Some(own) = c.lookup_peer(
        crate::peers::Identity::Document,
        &crate::peers::document(c.url.as_str()),
    ) else {
        return not_measured(
            id,
            "Not compared: not in the crawl records",
            json!({"title":title}),
            "not-compared",
        );
    };
    if let Some(reason) = crate::config::page_eligibility(c, &own, id) {
        return not_measured(
            id,
            format!("Not compared: {reason}"),
            json!({"title":title}),
            "not-compared",
        );
    }
    let key = |s: &str| crate::context::fold_text(re(r"\s+").replace_all(s, " ").trim());
    let dup = crate::config::matching_crawl_urls(
        c,
        id,
        &key(title),
        crate::peers::Comparison::Title,
        |page| page["title"].as_str().map(key),
    );
    if dup.count == 0 {
        pass(
            id,
            "Page title is unique",
            json!({"title":title,"url":c.url.as_str()}),
        )
    } else {
        warn(
            id,
            format!("Duplicate title found on {} pages", dup.count + 1),
            json!({"title":title,"duplicateUrls":dup.urls,"duplicateCount":dup.count,"impact":"Pages that share a title compete for the same query and look identical in results","recommendation":"Create unique, descriptive titles for each page (e.g., \"Page Topic | Brand Name\")"}),
        )
    }
}
