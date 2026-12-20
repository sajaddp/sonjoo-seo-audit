//! Native ports of upstream core, technical, crawl, redirect and URL checks.
use super::graph_store::GraphStore;
use super::language;
use crate::context::Context;
use crate::engine::robots_header_values;
use crate::rules::{compiled_regex as re, fail, not_measured, pass, warn};
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, OnceLock, Weak},
};
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

const HTML_CANONICAL_SELECTOR: &str = "head link[rel~=canonical i]";

#[cfg(test)]
mod cross_page_tests;

fn norm(s: &str) -> String {
    s.trim_end_matches('/').to_lowercase()
}
fn resource_url(url: &str) -> Option<Url> {
    let mut url = Url::parse(url).ok()?;
    url.set_fragment(None);
    Some(url)
}
pub(crate) fn resource_key(value: &str) -> String {
    resource_url(value).map_or_else(
        || value.to_owned(),
        |url| {
            if !url.as_str().contains('%') {
                return url.into();
            }
            re(r"%[[:xdigit:]]{2}")
                .replace_all(url.as_str(), |escape: &regex::Captures<'_>| {
                    let byte = u8::from_str_radix(&escape[0][1..], 16).expect("hex escape");
                    if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                        char::from(byte).to_string()
                    } else {
                        format!("%{byte:02X}")
                    }
                })
                .into_owned()
        },
    )
}
fn same_resource(left: &str, right: &str) -> bool {
    left == right || resource_key(left) == resource_key(right)
}
fn unique(values: Vec<String>) -> Vec<String> {
    let mut result = Vec::new();
    for v in values {
        if !result.contains(&v) {
            result.push(v)
        }
    }
    result
}
fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}
pub(crate) fn noindex(c: &Context) -> bool {
    crate::engine::google_directives(c)
        .iter()
        .any(|directive| matches!(directive.as_str(), "noindex" | "none"))
}
// Commas and semicolons can occur inside a link target or quoted parameter.
fn split_link_header(value: &str, delimiter: char) -> impl Iterator<Item = &str> {
    let mut in_target = false;
    let mut in_quotes = false;
    let mut escaped = false;
    value.split(move |character| {
        if in_target {
            in_target = character != '>';
            return false;
        }
        if in_quotes {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_quotes = false;
            }
            return false;
        }
        match character {
            '<' => in_target = true,
            '"' => in_quotes = true,
            _ => return character == delimiter,
        }
        false
    })
}

pub(crate) fn link_target_with_relation<'a>(value: &'a str, expected: &str) -> Option<&'a str> {
    split_link_header(value, ',').find_map(|link| link_target_for_relation(link, expected))
}

fn link_target_for_relation<'a>(link: &'a str, expected: &str) -> Option<&'a str> {
    let (target, parameters) = link.trim().strip_prefix('<')?.split_once('>')?;
    let parameters = parameters.trim_start().strip_prefix(';')?;
    let relation = split_link_header(parameters, ';')
        .filter_map(|parameter| parameter.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("rel"))?
        .1
        .trim();
    let matches_relation = if let Some(quoted) = relation.strip_prefix('"') {
        let quoted = quoted.strip_suffix('"')?;
        re(r"\\([ \t!-~])")
            .replace_all(quoted, "$1")
            .split_ascii_whitespace()
            .any(|token| token.eq_ignore_ascii_case(expected))
    } else {
        // Retain support for the legacy single-quoted token.
        relation
            .strip_prefix('\'')
            .and_then(|value| value.strip_suffix('\''))
            .unwrap_or(relation)
            .eq_ignore_ascii_case(expected)
    };
    let target = target.trim();
    (matches_relation && !target.is_empty()).then_some(target)
}

fn canonical_from_link_header(value: &str) -> Option<&str> {
    link_target_with_relation(value, "canonical")
}

fn header_canonical(c: &Context) -> Option<&str> {
    canonical_from_link_header(c.header("link")?)
}

fn html_canonical_base<'a>(document: &scraper::Html, fallback: Cow<'a, Url>) -> Cow<'a, Url> {
    static BASE: LazyLock<scraper::Selector> =
        LazyLock::new(|| scraper::Selector::parse("base[href]").unwrap());
    document
        .select(&BASE)
        .find(|base| base.value().name.ns.as_str() == "http://www.w3.org/1999/xhtml")
        .and_then(|base| base.value().attr("href"))
        .and_then(|href| fallback.join(href).ok())
        .filter(|url| !matches!(url.scheme(), "data" | "javascript"))
        .map_or(fallback, Cow::Owned)
}

fn preferred_canonical(c: &Context) -> Option<(Cow<'_, Url>, Cow<'_, str>)> {
    let response_url = c.document_url();
    if let Some(href) = canonical(c) {
        Some((
            html_canonical_base(&c.document, response_url),
            Cow::Owned(href),
        ))
    } else {
        Some((response_url, Cow::Borrowed(header_canonical(c)?)))
    }
}

pub(crate) fn observed_canonical(c: &Context) -> Option<Url> {
    let (base, href) = preferred_canonical(c)?;
    http_target(&base, &href)
}

fn http_target(base: &Url, href: &str) -> Option<Url> {
    let href = href.trim();
    if href.is_empty() {
        return None;
    }
    base.join(href)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
}
fn same_page(a: &Url, b: &Url) -> bool {
    a.as_str().split('#').next() == b.as_str().split('#').next()
}
fn declared_canonical_target(base: &Url, href: &str) -> String {
    base.join(href)
        .map(|url| url.to_string())
        .unwrap_or_else(|_| href.to_owned())
}
fn canonical(c: &Context) -> Option<String> {
    c.attr(HTML_CANONICAL_SELECTOR, "href")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
fn txt(e: &scraper::ElementRef<'_>) -> String {
    e.text().collect::<String>().trim().to_string()
}
fn jslen(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn run(c: &Context) -> Vec<Value> {
    run_filtered(c, &[])
}

/// Evaluate only selected categories, avoiding unrelated network probes.
pub fn run_filtered(c: &Context, categories: &[String]) -> Vec<Value> {
    let enabled = |id: &str| {
        c.category_enabled(id) && (categories.is_empty() || categories.iter().any(|c| c == id))
    };
    let mut out = Vec::new();
    if enabled("core") {
        core(c, &mut out);
    }
    if enabled("url") {
        url_rules(c, &mut out);
    }
    if enabled("technical") {
        technical(c, &mut out);
    }
    if enabled("redirect") {
        redirects(c, &mut out);
    }
    if enabled("crawl") {
        crawl(c, &mut out);
    }
    out
}

fn core(c: &Context, o: &mut Vec<Value>) {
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
fn robots(c: &Context, o: &mut Vec<Value>) {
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

fn unavailable_values(text: &str) -> Vec<String> {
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
fn unavailable_stamp(date: jiff::Timestamp) -> String {
    jiff::fmt::temporal::DateTimePrinter::new()
        .timestamp_with_offset_to_string(&date, jiff::tz::Offset::UTC)
}

fn parse_unavailable(value: &str) -> Option<jiff::Timestamp> {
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
fn unavailable(c: &Context, o: &mut Vec<Value>) {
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
fn title_unique(c: &Context, title: &str) -> Value {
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

pub(super) fn percent_decode(s: &str) -> Option<String> {
    let mut b = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let h = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            b.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            b.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(b).ok()
}
fn uppercase_path_letters(path: &str) -> Vec<String> {
    re(r"%[[:xdigit:]]{2}|[A-Z]")
        .find_iter(path)
        .filter(|m| m.len() == 1)
        .map(|m| m.as_str().to_string())
        .collect()
}
fn url_rules(c: &Context, o: &mut Vec<Value>) {
    let url = c.url.as_str();
    let path = c.url.path();
    let query = c.url.query().map(|s| format!("?{s}")).unwrap_or_default();
    let full = format!("{path}{query}");
    let n = jslen(url);
    let d = json!({"url":url,"length":n,"maxRecommended":75,"maxAcceptable":200});
    o.push(if n <= 75 {
        pass(
            "url-length",
            format!("URL length is {n} characters (good, <= 75)"),
            d,
        )
    } else if n <= 200 {
        warn(
            "url-length",
            format!("URL length is {n} characters (recommended: <= 75)"),
            d,
        )
    } else {
        fail(
            "url-length",
            format!("URL length is {n} characters (exceeds 200 limit)"),
            d,
        )
    });
    o.push(if path.contains("//"){fail("url-double-slash","URL path contains double slashes",json!({"url":url,"path":path,"fix":format!("Remove double slashes: {}",re(r"/{2,}").replace_all(path,"/"))}))}else{pass("url-double-slash","URL path has no double slashes",json!({"url":url,"path":path}))});
    let upper = uppercase_path_letters(path);
    o.push(if upper.is_empty(){pass("url-uppercase","URL path is all lowercase",json!({"url":url,"path":path}))}else{let n=upper.len();let chars=unique(upper);warn("url-uppercase",format!("URL path contains {n} uppercase character(s): {}",chars.join(", ")),json!({"url":url,"path":path,"uppercaseCharacters":chars,"uppercaseCount":n,"fix":format!("Change URL to lowercase: {}",path.to_lowercase())}))});
    let n = path.matches('_').count();
    o.push(if n==0{pass("url-underscores",if path=="/"||path.is_empty(){"Root path has no underscores"}else{"URL path uses no underscores"},json!({"url":url,"path":path}))}else{warn("url-underscores",format!("URL path contains {n} underscore(s); use hyphens instead"),json!({"url":url,"path":path,"underscoreCount":n,"fix":format!("Replace underscores with hyphens: {}",path.replace('_',"-"))}))});
    let decoded = percent_decode(path);
    o.push(match &decoded {
        Some(decoded_path) if decoded_path.is_ascii() => pass(
            "url-non-ascii", "URL path contains only ASCII characters", json!({"url":url,"path":path}),
        ),
        Some(decoded_path) => {
            let characters = unique(decoded_path.chars().filter(|ch| !ch.is_ascii())
                .map(|ch| ch.to_string()).collect());
            pass("url-non-ascii", "URL path contains valid percent-encoded Unicode",
                json!({"url":url,"path":path,"decodedPath":decoded_path,"nonAsciiCharacters":characters,
                    "nonAsciiCount":decoded_path.chars().filter(|ch| !ch.is_ascii()).count()}))
        }
        None => warn("url-non-ascii", "URL path contains malformed escapes or invalid UTF-8", json!({"url":url,"path":path})),
    });
    let has_encoded_spaces = full.contains("%20");
    let has_decoded_path_spaces = decoded.as_ref().is_some_and(|path| path.contains(' '));
    o.push(if has_encoded_spaces || has_decoded_path_spaces {
        let fix = if path.contains("%20") {
            format!("Replace spaces with hyphens: {}", path.replace("%20", "-"))
        } else {
            "Review spaces in query parameter values and use a space-free slug when appropriate".to_owned()
        };
        fail("url-spaces", "URL contains spaces; use hyphens as word separators", json!({"url":url,"path":path,"hasEncodedSpaces":has_encoded_spaces,"hasLiteralSpaces":has_decoded_path_spaces,"fix":fix}))
    } else if decoded.is_none() {
        pass("url-spaces", "Could not parse URL", json!({"url":url}))
    } else {
        pass("url-spaces", "URL contains no spaces", json!({"url":url,"path":path}))
    });
    let segments: Vec<_> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase())
        .collect();
    let dupe = unique(
        segments
            .windows(2)
            .filter(|s| s[0] == s[1])
            .map(|s| s[1].clone())
            .collect(),
    );
    o.push(if dupe.is_empty(){pass("url-repetitive-path","URL path has no repetitive segments",json!({"url":url,"path":path,"segments":segments}))}else{fail("url-repetitive-path",format!("URL path contains repetitive segments: {}",dupe.iter().map(|d|format!("/{d}/{d}/")).collect::<Vec<_>>().join(", ")),json!({"url":url,"path":path,"segments":segments,"repeatedSegments":dupe,"fix":"Remove duplicate consecutive path segments"}))});
    let params: Vec<_> = c
        .url
        .query_pairs()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let names: Vec<_> = params.iter().map(|p| p.0.clone()).collect();
    let n = names.len();
    let mut d = json!({"url":url,"parameterCount":n,"parameters":names});
    let repeats = unique(
        names
            .iter()
            .filter(|s| names.iter().filter(|x| *x == *s).count() > 1)
            .cloned()
            .collect(),
    );
    let marks = url.matches('?').count();
    o.push(if marks>1||!repeats.is_empty(){let mut issues:Vec<String>=Vec::new();if marks>1{issues.push(format!("query string contains {marks} '?' characters"));}
if !repeats.is_empty(){issues.push(format!("repetitive parameter(s): {}",repeats.join(", ")));}d["questionMarkCount"]=json!(marks);d["repetitiveParameters"]=json!(repeats);d["uniqueParameterCount"]=json!(unique(names.clone()).len());d["fix"]=json!("Fix the query string: join values of repeated parameters and ensure only one '?' separates the path from the query");warn("url-parameters",format!("URL query string is malformed: {}",issues.join("; ")),d)}else if n<=2{pass("url-parameters",if n==0{"URL has no query parameters".into()}else{format!("URL has {n} query parameter(s) (acceptable)")},d)}else if n<=5{d["fix"]=json!("Reduce query parameters or use canonical tags to consolidate variations");warn("url-parameters",format!("URL has {n} query parameters: {}",names.join(", ")),d)}else{d["fix"]=json!("Remove unnecessary query parameters and use canonical tags for equivalent URLs");fail("url-parameters",format!("URL has {n} query parameters (exceeds 5): {}",names.join(", ")),d)});
    let tracking = "utm_source utm_medium utm_campaign utm_term utm_content utm_id gclid gclsrc dclid wbraid gbraid fbclid fb_action_ids fb_action_types fb_source msclkid mc_cid mc_eid _hsenc _hsmi __hstc __hsfp hsCtaTracking ref affiliate_id zanpid spm";
    let trackers: Vec<_> = names
        .iter()
        .filter(|k| tracking.split(' ').any(|t| t.eq_ignore_ascii_case(k)))
        .cloned()
        .collect();
    o.push(if trackers.is_empty(){pass("url-tracking-params","No tracking parameters found in URL",json!({"url":url}))}else{warn("url-tracking-params",format!("URL contains {} tracking parameter(s): {}",trackers.len(),trackers.join(", ")),json!({"url":url,"trackingParameters":trackers,"trackingParameterCount":trackers.len(),"fix":"Use canonical tags to point to the clean URL without tracking parameters"}))});
    let search=params.iter().find(|(k,_)|"q query search s keyword keywords search_query searchterm search_term terme buscar recherche suche".split(' ').any(|x|x==k.to_lowercase()));
    let search_path = re(r"(?i)/(search|results|search-results|site-search)/?$").is_match(path);
    o.push(if let Some((k,v))=search{warn("url-internal-search",if search_path{format!("URL appears to be an internal search page (path: {path}, param: {k})")}else{format!("URL may be an internal search page (param: {k}={v})")},json!({"url":url,"path":path,"searchParameter":k,"searchValue":v,"fix":"Add noindex directive to prevent search result pages from being indexed"}))}else if search_path&&!query.is_empty(){warn("url-internal-search",format!("URL path suggests a search results page: {path}"),json!({"url":url,"path":path,"fix":"Add noindex directive if this is an internal search results page"}))}else{pass("url-internal-search","URL does not appear to be an internal search page",json!({"url":url}))});
    let mut session = None;
    for pattern in [
        "phpsessid",
        "jsessionid",
        "sid",
        "sessionid",
        "session_id",
        "aspsessionid",
        "cfid",
        "cftoken",
        "zenid",
    ] {
        if re(&format!(
            r"(?i)[?&;]{pattern}{}",
            if pattern == "aspsessionid" { "" } else { "=" }
        ))
        .is_match(&full)
        {
            session = Some(pattern);
            break;
        }
    }
    o.push(if let Some(s)=session{fail("url-session-ids",format!("Session ID found in URL ([?&;]{s})"),json!({"url":url,"path":path,"query":query,"matchedPattern":format!("[?&;]{s}"),"fix":"Use cookies for session management instead of URL parameters"}))}else if re(r"(?i)/(phpsessid[=/]|jsessionid[=/]|sid[=/][0-9a-f]{16,}|session/[0-9a-f-]{20,})|;jsessionid=").is_match(path){fail("url-session-ids","Session ID embedded in URL path",json!({"url":url,"path":path,"fix":"Use cookies for session management instead of URL path segments"}))}else{pass("url-session-ids","No session IDs found in URL",json!({"url":url}))});
    o.push(protocol_duplicate(c));
    slug_rules(c, o);
}
fn protocol_duplicate(c: &Context) -> Value {
    let id = "url-http-https-duplicate";
    let url = c.url.as_str();
    let Some(canonical) = canonical(c) else {
        return pass(
            id,
            "No canonical URL specified (no protocol mismatch to check)",
            json!({"url":url,"canonical":null}),
        );
    };
    let target = match Url::parse(&canonical) {
        Ok(target) if matches!(target.scheme(), "http" | "https") => target,
        Err(url::ParseError::RelativeUrlWithoutBase) => {
            return pass(
                id,
                "Canonical URL is relative (no protocol mismatch possible)",
                json!({"url":url,"canonical":canonical}),
            );
        }
        _ => return pass(id, "Could not parse URL or canonical", json!({"url":url})),
    };
    let page = c.document_url();
    let page_protocol = format!("{}:", page.scheme());
    let canonical_protocol = format!("{}:", target.scheme());
    if page_protocol == canonical_protocol {
        return pass(
            id,
            "Canonical URL protocol matches page URL protocol",
            json!({"url":url,"protocol":page_protocol,"canonical":canonical}),
        );
    }
    let matches_resource = page.host_str() == target.host_str()
        && page.port() == target.port()
        && page.path() == target.path()
        && page.query() == target.query();
    let mut details = json!({
        "url":url,"pageProtocol":page_protocol,"canonical":canonical,
        "canonicalProtocol":canonical_protocol
    });
    if matches_resource {
        details["fix"] = json!(format!("Update canonical to use {page_protocol}//: {page}"));
        warn(
            id,
            format!(
                "Canonical protocol ({canonical_protocol}//) differs from page protocol ({page_protocol}//)"
            ),
            details,
        )
    } else {
        pass(
            id,
            "Canonical target does not identify a protocol variant of this URL",
            details,
        )
    }
}

fn slug_rules(c: &Context, o: &mut Vec<Value>) {
    let url = c.url.as_str();
    let path = c.url.path();
    let full = format!(
        "{}{}",
        path,
        c.url.query().map(|s| format!("?{s}")).unwrap_or_default()
    );
    let dynamic = [
        r"^/?(\?|#)",
        r"(?i)\.(php|asp|aspx|jsp|cgi)\?",
        r"(?i)^/?node/\d+$",
        r"(?i)^/?\?p=\d+$",
        r"(?i)^/?index\.(php|html?)(\?|$)",
    ]
    .iter()
    .any(|s| re(s).is_match(&full));
    let generic = !dynamic
        && [
            r"^/?\d+$",
            r"(?i)^/?(p|post|page|article|product|item|id)[-_]?\d+$",
            r"(?i)^/?\w+[-_]?\d{4,}$",
            r"(?i)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
            r"(?i)^/?\w*[0-9a-f]{16,}\w*$",
            r"(?i)^/?untitled(-\d+)?$",
            r"(?i)^/?new-page(-\d+)?$",
            r"(?i)^/?copy(-of)?(-\d+)?$",
        ]
        .iter()
        .any(|s| re(s).is_match(path));
    let slugs: Vec<_> = if dynamic || generic {
        vec![]
    } else {
        path.split('/')
            .filter(|s| !s.is_empty())
            .map(|s| re(r"\.[^.]+$").replace(s, "").to_string())
            .collect()
    };
    let descriptive = !dynamic
        && !generic
        && slugs.iter().any(|segment| {
            let Some(segment) = percent_decode(segment) else {
                return false;
            };
            (segment.chars().count() >= 3
                || (!segment.is_ascii() && segment.chars().any(char::is_alphabetic)))
                && !re(r"^\d+$").is_match(&segment)
                && !re(r"(?i)^[0-9a-f]{8,}$").is_match(&segment)
                && (if segment.is_ascii() {
                    re(r"\p{L}{2,}").is_match(&segment)
                } else {
                    segment.chars().any(char::is_alphabetic)
                })
        });
    let d = json!({"url":url,"path":path,"slugSegments":slugs,"hasDescriptiveSlug":descriptive,"isGeneric":generic,"isDynamic":dynamic});
    o.push(if path == "/" {
        pass(
            "url-slug-keywords",
            "The homepage does not need a descriptive slug",
            d,
        )
    } else if dynamic {
        fail(
            "url-slug-keywords",
            "URL uses dynamic parameters instead of descriptive slugs",
            d,
        )
    } else if generic {
        fail(
            "url-slug-keywords",
            "URL uses generic identifiers instead of descriptive keywords",
            d,
        )
    } else if descriptive {
        pass(
            "url-slug-keywords",
            format!("URL contains descriptive keywords: {}", slugs.join("/")),
            d,
        )
    } else {
        warn(
            "url-slug-keywords",
            "URL path may lack descriptive keywords",
            d,
        )
    });
    let decoded = percent_decode(path);
    let persian = language::persian_page(c);
    let slug = decoded.as_deref().unwrap_or_default();
    let slug = if persian {
        slug.strip_prefix("/fa/")
            .or_else(|| slug.strip_prefix("/fa-IR/"))
            .unwrap_or(slug)
    } else {
        slug
    };
    let slug_words = slug
        .split(['/', '-', '_', ' '])
        .filter(|w| w.chars().any(char::is_alphabetic));
    let supported = if persian {
        language::persian_text(slug) && slug_words.clone().nth(1).is_some()
    } else {
        crate::context::english_document(&c.document) && slug.is_ascii()
    };
    if decoded.is_none() || !supported {
        o.push(not_measured(
            "url-stop-words",
            "Stop words require an English page and ASCII slug, or a Persian page and at least two Persian slug words",
            json!({"url":url,"path":path}),
            "could-not-verify",
        ));
        return;
    }
    let stop = "a an the about above after at before below between by for from in into of on to under with without and but or nor so yet i me my you your he she it its we our they their this that these those which who whom is are was were be been being have has had do does did can could will would should just only also very really now then here there when where why how all each every both few more most other some any no not";
    let mut words = Vec::new();
    if persian {
        words.extend(slug_words.map(str::to_owned));
    } else {
        for segment in slug.split('/').filter(|s| !s.is_empty()) {
            let clean = re(r"\.[^.]+$").replace(segment, "").to_string();
            for w in clean.split(['-', '_']) {
                let mut part = String::new();
                for ch in w.chars() {
                    if ch.is_ascii_uppercase() && !part.is_empty() {
                        words.push(part.to_lowercase());
                        part.clear();
                    }
                    part.push(ch);
                }
                if !part.is_empty() {
                    words.push(part.to_lowercase());
                }
            }
        }
    }
    let is_stop = |w: &str| {
        if persian {
            language::persian_stop_word(&language::fold_arabic(w))
        } else {
            stop.split(' ').any(|s| s == w)
        }
    };
    let keeps: Vec<_> = ["how-to", "howto", "what-is", "whatis"]
        .iter()
        .filter(|k| path.to_lowercase().contains(**k))
        .flat_map(|k| k.split('-'))
        .collect();
    let sw: Vec<_> = words
        .iter()
        .filter(|w| !keeps.contains(&w.as_str()) && is_stop(w))
        .cloned()
        .collect();
    let ratio = if words.is_empty() {
        0.
    } else {
        sw.len() as f64 / words.len() as f64
    };
    let sw = unique(sw);
    let percent = (ratio * 100.).round() as u64;
    let non: Vec<_> = words.iter().filter(|w| !is_stop(w)).cloned().collect();
    let suggestions = if !sw.is_empty() && !non.is_empty() {
        vec![format!("Consider: /{}", non.join("-"))]
    } else {
        vec![]
    };
    let d = json!({"url":url,"path":path,"words":words,"stopWordsFound":sw,"stopWordCount":sw.len(),"stopWordRatio":percent,"suggestions":suggestions});
    o.push(if sw.is_empty() {
        pass("url-stop-words", "URL contains no stop words", d)
    } else if ratio <= 0.4 {
        pass(
            "url-stop-words",
            format!(
                "URL contains {} stop word(s) but ratio is acceptable ({percent}%)",
                sw.len()
            ),
            d,
        )
    } else {
        warn(
            "url-stop-words",
            format!(
                "URL contains {} stop words ({}): {percent}% of slug",
                sw.len(),
                sw.join(", ")
            ),
            d,
        )
    });
}

fn technical(c: &Context, o: &mut Vec<Value>) {
    let s = c.status;
    let url = c.url.as_str();
    let path = c.url.path();
    let rt = c.response_time_ms;
    o.push(if let Some(ct)=c.header("content-type"){let mt=ct.split(';').next().unwrap_or("").trim().to_lowercase();if ["text/html","application/xhtml+xml"].contains(&mt.as_str()){pass("technical-bad-content-type",format!("Content-Type is correct: {ct}"),json!({"contentType":ct,"mediaType":mt}))}else{fail("technical-bad-content-type",format!("Incorrect Content-Type \"{ct}\" for an HTML page"),json!({"contentType":ct,"mediaType":mt,"expected":["text/html","application/xhtml+xml"],"fix":format!("Change the Content-Type header from \"{mt}\" to \"text/html; charset=utf-8\"")}))}}else{warn("technical-bad-content-type","Content-Type header is missing",json!({"contentType":null,"fix":"Add a Content-Type header to the response (e.g., \"text/html; charset=utf-8\")"}))});
    o.push(if s!=200{pass("technical-empty-html",format!("Page returns {s}; empty HTML check applies to 200 responses"),json!({"statusCode":s}))}else if c.html.trim().is_empty(){fail("technical-empty-html","Page returns 200 but the response HTML is missing (empty body)",json!({"statusCode":s,"htmlLength":jslen(&c.html),"fix":"Investigate why the server returns no HTML; restore the content or serve a 404/410 if it should not exist"}))}else if c.select("head,body").iter().all(|e|e.inner_html().trim().is_empty()){fail("technical-empty-html","Page returns 200 but the HTML has no meaningful content (empty <head> and empty or missing <body>)",json!({"statusCode":s,"htmlLength":jslen(&c.html),"fix":"Investigate why the document renders no content; restore the content or serve a 404/410 if it should not exist"}))}else{pass("technical-empty-html","Page contains meaningful HTML content",json!({"statusCode":s,"htmlLength":jslen(&c.html)}))});
    o.push(if rt>10000.{fail("technical-timeout",format!("Page response time is {rt}ms (effectively a timeout for most crawlers)"),json!({"responseTimeMs":rt,"threshold":10000,"fix":"Investigate server performance; optimize database queries, enable caching, use a CDN, or scale server resources"}))}else if rt>=3000.{warn("technical-timeout",format!("Page response time is {rt}ms (slow; may timeout for some crawlers)"),json!({"responseTimeMs":rt,"threshold":3000,"fix":"Optimize server response time to under 3 seconds; consider caching, CDN, or reducing server-side processing"}))}else{pass("technical-timeout",format!("Page response time is {rt}ms"),json!({"responseTimeMs":rt}))});
    let label = match s {
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        520 => "Unknown Error (Cloudflare)",
        521 => "Web Server Is Down (Cloudflare)",
        522 => "Connection Timed Out (Cloudflare)",
        523 => "Origin Is Unreachable (Cloudflare)",
        524 => "A Timeout Occurred (Cloudflare)",
        525 => "SSL Handshake Failed (Cloudflare)",
        526 => "Invalid SSL Certificate (Cloudflare)",
        _ => "Server Error",
    };
    o.push(if s>=500{fail("technical-server-error",format!("Page returned {s} {label}"),json!({"statusCode":s,"label":label,"fix":"Investigate server logs and resolve the underlying error; ensure the page returns a 200 status for valid content"}))}else{pass("technical-server-error",if (200..300).contains(&s){"Page returned a successful response"}else{"No server error detected"},json!({"statusCode":s}))});
    let label = match s {
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        418 => "I'm a Teapot",
        422 => "Unprocessable Entity",
        423 => "Locked",
        429 => "Too Many Requests",
        451 => "Unavailable For Legal Reasons",
        _ => "Client Error",
    };
    o.push(if s==404{pass("technical-4xx-non-404","Page returns 404 (handled by dedicated 404 rules)",json!({"statusCode":s}))}else if !(400..500).contains(&s){pass("technical-4xx-non-404","No client error detected",json!({"statusCode":s}))}else{let (msg,fix)=match s{401=>(format!("Page requires authentication (401 {label})"),"Ensure public pages do not require authentication; if authentication is intentional, block the page from crawlers via robots.txt"),403=>(format!("Page is forbidden (403 {label})"),"Check server permissions and access controls; if the page should be public, fix the configuration"),410=>(format!("Page is permanently gone (410 {label})"),"Remove internal links pointing to this URL; 410 tells search engines the page is intentionally removed"),429=>(format!("Rate limited (429 {label})"),"The server is rate limiting requests; consider increasing rate limits for search engine crawlers or reduce crawl concurrency"),_=>(format!("Page returned client error {s} {label}"),"Investigate and resolve the client error; ensure the page returns a proper response for search engines")};let d=json!({"statusCode":s,"label":label,"fix":fix});if s==410||s==429{warn("technical-4xx-non-404",msg,d)}else{fail("technical-4xx-non-404",msg,d)}});
    let actions: Vec<_> = c
        .select("form")
        .iter()
        .filter(|e| {
            e.value()
                .attr("method")
                .unwrap_or("get")
                .trim()
                .eq_ignore_ascii_case("get")
        })
        .map(|e| {
            let a = e.value().attr("action").unwrap_or("").trim();
            if a.is_empty() {
                "(current URL)".into()
            } else {
                a.to_string()
            }
        })
        .collect();
    o.push(if actions.is_empty(){pass("technical-form-get-method","No forms using the GET method found",Value::Null)}else{warn("technical-form-get-method",format!("Page contains {} form(s) using the GET method; submitted data will be appended to the URL",actions.len()),json!({"formCount":actions.len(),"actions":actions,"fix":"Switch the form method to POST, or block the form action URL from crawlers via robots.txt if GET URLs are intentional"}))});
    for (id, pattern, kind, key, fix) in [
        (
            "technical-duplicate-ga",
            r"\bUA-\d+(?:-\d+)?\b|\bG-[A-Z0-9]+\b",
            "Google Analytics property",
            "propertyIds",
            "Verify all properties are intentional; remove duplicate or legacy tracking codes where possible",
        ),
        (
            "technical-duplicate-gtm",
            r"\bGTM-[A-Z0-9]+\b",
            "Google Tag Manager container",
            "containerIds",
            "Verify all containers are intentional; consolidate into a single container where possible",
        ),
    ] {
        let mut ids = Vec::new();
        for e in c.select("script") {
            for source in [e.value().attr("src").unwrap_or(""), &e.inner_html()] {
                for m in re(pattern).find_iter(source) {
                    ids.push(m.as_str().to_string());
                }
            }
        }
        ids = unique(ids);
        ids.sort();
        let mut d = json!({});
        d[key] = json!(ids);
        o.push(if ids.len() > 1 {
            d["fix"] = json!(fix);
            warn(
                id,
                format!(
                    "Page contains {} distinct {}{}: {}",
                    ids.len(),
                    if id.ends_with("ga") {
                        "Google Analytics propert"
                    } else {
                        "Google Tag Manager container"
                    },
                    if id.ends_with("ga") { "ies" } else { "s" },
                    ids.join(", ")
                ),
                d,
            )
        } else {
            pass(
                id,
                if ids.len() == 1 {
                    format!("Page contains a single {kind}: {}", ids[0])
                } else {
                    format!(
                        "No {} found",
                        if id.ends_with("ga") {
                            "Google Analytics properties"
                        } else {
                            "Google Tag Manager containers"
                        }
                    )
                },
                d,
            )
        });
    }
    let google = re(
        r"googletagmanager\.com|google-analytics\.com|gtag\s*\(|\bG-[A-Z0-9]{4,}\b|\bUA-\d+-\d+\b",
    )
    .is_match(&c.html);
    let consent = re(r#"gtag\s*\(\s*['"]consent['"]|ad_user_data|ad_personalization|ad_storage"#)
        .is_match(&c.html);
    o.push(if !google{pass("technical-consent-mode","No Google tag found",json!({"googleTag":false}))}else if consent{pass("technical-consent-mode","Google tag is paired with a consent update",json!({"googleTag":true,"consent":true}))}else{warn("technical-consent-mode","Google tag is present and no consent update was found",json!({"googleTag":true,"consent":false,"recommendation":"Call gtag('consent', 'default', ...) with ad_storage, ad_user_data, and ad_personalization before the tag loads."}))});
    let mut issues: Vec<String> = Vec::new();
    let plen = jslen(path);
    let total = jslen(url);
    if path.contains('_') {
        issues.push("URL contains underscores (use hyphens instead)".into());
    }
    let has_uppercase = !uppercase_path_letters(path).is_empty();
    if has_uppercase {
        issues.push("URL contains uppercase letters (should be lowercase)".into());
    }
    if plen > 100 {
        issues.push(format!(
            "URL path is {plen} characters (recommended max: 100)"
        ));
    }
    if total > 2048 {
        issues.push(format!(
            "Total URL length is {total} characters (max: 2048)"
        ));
    }
    if path.contains("--") {
        issues.push("URL contains multiple consecutive hyphens".into());
    }
    let decoded_path = percent_decode(path);
    let special = unique(
        decoded_path
            .as_deref()
            .unwrap_or(path)
            .chars()
            .filter(|ch| {
                !ch.is_alphanumeric()
                    && !"-_./\u{200c}\u{200d}".contains(*ch)
                    && !re(r"^\p{M}$").is_match(ch.encode_utf8(&mut [0; 4]))
            })
            .map(|ch| ch.to_string())
            .collect(),
    );
    if !special.is_empty() {
        issues.push(format!(
            "URL contains special characters: {}",
            special.join(", ")
        ));
    }
    if re(r"(?i)\.(php|asp|aspx|jsp|cgi)$").is_match(path) {
        issues.push("URL contains server-side file extension (consider clean URLs)".into());
    }
    let n = c.url.query_pairs().count();
    if n > 3 {
        issues.push(format!(
            "URL has {n} query parameters (may impact crawlability)"
        ));
    }
    let mut d = json!({"url":url,"path":path,"pathLength":plen,"totalLength":total});
    o.push(if issues.is_empty() {
        pass(
            "technical-url-structure",
            "URL follows SEO best practices",
            d,
        )
    } else {
        d["issues"] = json!(issues);
        if path.contains('_') || has_uppercase {
            fail(
                "technical-url-structure",
                format!("URL has structural issues: {}", issues.join("; ")),
                d,
            )
        } else {
            warn(
                "technical-url-structure",
                format!("URL has minor structural issues: {}", issues.join("; ")),
                d,
            )
        }
    });
    technical_slashes(c, o);
    soft404(c, o);
    technical_network(c, o);
}
// Common literal error-page headings and opening sentences. These are
// evidence cues, never a classification in isolation.
const SOFT_404_PHRASES: &[(&str, &str, &str)] = &[
    ("fa", "صفحه یافت نشد", "صفحه مورد نظر یافت نشد"),
    ("ar", "الصفحة غير موجودة", "الصفحة المطلوبة غير موجودة"),
    ("he", "הדף לא נמצא", "הדף המבוקש לא נמצא"),
    (
        "de",
        "seite nicht gefunden",
        "die angeforderte seite wurde nicht gefunden",
    ),
    ("fr", "page introuvable", "la page demandée est introuvable"),
    (
        "es",
        "página no encontrada",
        "no se ha encontrado la página solicitada",
    ),
    (
        "pt",
        "página não encontrada",
        "a página solicitada não foi encontrada",
    ),
    (
        "ru",
        "страница не найдена",
        "запрошенная страница не найдена",
    ),
    ("tr", "sayfa bulunamadı", "aradığınız sayfa bulunamadı"),
    ("zh", "页面未找到", "您请求的页面不存在"),
    (
        "ja",
        "ページが見つかりません",
        "お探しのページが見つかりません",
    ),
];

fn soft404(c: &Context, o: &mut Vec<Value>) {
    const ID: &str = "technical-soft-404";
    if !c.rule_enabled(ID) {
        return;
    }
    let status = c.status;
    if status != 200 {
        o.push(pass(
            ID,
            if matches!(status, 404 | 410) {
                format!("Page returns an actual HTTP {status} response")
            } else {
                "Page does not return 200 status code; not a soft 404 candidate".into()
            },
            json!({"statusCode":status}),
        ));
        return;
    }

    // Use the rendered representation when one was requested, provided it
    // represents the same response URL. A failed render is not a healthy page.
    let rendered = c.rendered_html.as_ref().filter(|_| {
        c.rendered_document_url()
            .is_some_and(|url| same_page(&url, &c.document_url()))
            && c.render_diagnostics
                .as_ref()
                .and_then(|details| details["documentStatus"].as_u64())
                .is_none_or(|status| status == 200)
    });
    if rendered.is_none()
        && (c.expects_rendered_document
            || c.rendered_html.is_some()
            || c.render_diagnostics.is_some())
    {
        o.push(not_measured(
            ID,
            "The rendered HTTP 200 document could not be verified",
            json!({"statusCode":status,"contentSource":"rendered"}),
            "could-not-verify",
        ));
        return;
    }
    let rendered_document = rendered.map(|html| scraper::Html::parse_document(html));
    let document = rendered_document.as_ref().unwrap_or(&c.document);
    let source = if rendered.is_some() {
        "rendered"
    } else {
        "response"
    };

    let language = crate::context::document_language(document);
    let primary_language = language.as_ref().map(|id| id.language.as_str());
    let mut supports_language = primary_language == Some("en")
        || SOFT_404_PHRASES
            .iter()
            .any(|(code, _, _)| primary_language == Some(*code));
    let (h1, body, has_other_content, heading_offset) = soft404_primary_content(document);
    let words = (!crate::context::needs_word_dictionary(&h1)
        && !crate::context::needs_word_dictionary(&body))
    .then(|| h1.unicode_words().count() + body.unicode_words().count());
    let mut details = json!({"statusCode":status,"wordCount":words,"contentSource":source,
        "documentLanguage":primary_language});
    if !has_other_content && h1.is_empty() {
        o.push(not_measured(
            ID,
            "No primary content was available to assess the HTTP 200 response",
            details,
            "could-not-verify",
        ));
        return;
    }

    let opts = crate::config::read_rule_options(c, ID);
    let title = crate::context::document_title(document).unwrap_or_default();
    let title_signal = soft404_heading_signal(&title, &opts["extra_title_phrases"]);
    let h1_signal = soft404_heading_signal(&h1, &opts["extra_title_phrases"]);
    let normalized_body = soft404_normalize(&body);
    static MISSING_PAGE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:sorry[,.!:]? +)?(?:(?:the requested|this|that|the) ",
            r"(?:page|url|resource|product|article)(?: you (?:requested|are looking for|'re looking for))? ",
            r"(?:was not found|could not be found|cannot be found|doesn't exist|does not exist|",
            r"is no longer available|has been removed|has been deleted)|",
            r"(?:we )?(?:couldn't|could not|can't|cannot) find (?:the|this|that) ",
            r"(?:page|url|resource)(?: you (?:requested|are looking for|'re looking for))?|",
            r"(?:404(?: error)?|error 404)(?:[ :–—-]+(?:page )?not found)?|page not found)",
            r"(?:[.!?,:;…]|$)"
        ))
        .expect("valid missing-page expression")
    });
    let opening_signal = |opening: &str| {
        MISSING_PAGE
            .find(opening)
            .map(|hit| hit.as_str().to_owned())
            .or_else(|| {
                SOFT_404_PHRASES.iter().find_map(|(_, heading, body)| {
                    [*body, *heading]
                        .into_iter()
                        .find(|phrase| {
                            opening.strip_prefix(*phrase).is_some_and(|rest| {
                                rest.is_empty()
                                    || rest.starts_with([
                                        '.', '!', '?', ':', '،', '؟', '。', '！', '？',
                                    ])
                            })
                        })
                        .map(str::to_owned)
                })
            })
    };
    let body_signal = opening_signal(&normalized_body)
        .or_else(|| {
            // Breadcrumbs or introductory chrome can precede an error H1.
            // Check the first prose following that heading as a separate cue.
            let offset = heading_offset
                .filter(|&offset| h1_signal.is_some() && !body[..offset].trim().is_empty())?;
            let after_heading = soft404_normalize(&body[offset..]);
            opening_signal(&after_heading)
        })
        .or_else(|| {
            opts["extra_body_phrases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(soft404_normalize)
                .filter(|phrase| !phrase.is_empty())
                .find(|phrase| {
                    let is_word = |ch: char| {
                        ch.is_alphanumeric()
                            || matches!(ch, '\u{200c}' | '\u{200d}')
                            || re(r"^\p{M}$").is_match(ch.encode_utf8(&mut [0; 4]))
                    };
                    normalized_body
                        .match_indices(phrase.as_str())
                        .any(|(start, hit)| {
                            !normalized_body[..start]
                                .chars()
                                .next_back()
                                .is_some_and(is_word)
                                && !normalized_body[start + hit.len()..]
                                    .chars()
                                    .next()
                                    .is_some_and(is_word)
                        })
                })
        });

    // A duplicated heading can label a healthy article. A heading needs
    // supporting error prose unless the document is otherwise an error shell.
    let heading_signal = title_signal.is_some() || h1_signal.is_some();
    let error_template = !has_other_content
        && title_signal
            .as_ref()
            .zip(h1_signal.as_ref())
            .is_some_and(|(title, h1)| title != h1);
    let confirmed = body_signal.is_some() && heading_signal || error_template;
    // The existing word ceilings qualify uncertainty, never a defect.
    let below_ceiling = |key: &str, fallback| {
        words.is_none_or(|n| (n as f64) < opts[key].as_f64().unwrap_or(fallback))
    };
    let isolated_heading = heading_signal && below_ceiling("min_words", 500.);
    let isolated_body = body_signal.is_some() && below_ceiling("min_words_body", 100.);
    if primary_language == Some("en") {
        supports_language = crate::context::english_document(document)
            && !crate::context::needs_word_dictionary(&body);
    }
    o.push(if confirmed || isolated_heading || isolated_body {
        let indicators: Vec<_> = [
            ("title reads", &title_signal),
            ("primary H1 reads", &h1_signal),
            ("primary text says", &body_signal),
        ]
        .into_iter()
        .filter_map(|(source, value)| value.as_ref().map(|value| format!("{source} \"{value}\"")))
        .collect();
        details["title"] = json!(title);
        details["h1"] = json!(h1);
        details["indicators"] = json!(indicators);
        if confirmed {
            details["fix"] = json!("If the content is missing, return HTTP 404 or 410. If it should exist, restore the content.");
            fail(ID, "HTTP 200 response resembles a missing-page error", details)
        } else {
            not_measured(
                ID,
                "A possible missing-page signal could not be corroborated",
                details,
                "could-not-verify",
            )
        }
    } else if supports_language {
        pass(ID, "No supported missing-page pattern was detected", details)
    } else {
        not_measured(
            ID,
            "No corroborated missing-page pattern was found; the language of the primary content could not be assessed reliably",
            details,
            "could-not-verify",
        )
    });
}

fn soft404_normalize(text: &str) -> String {
    crate::context::fold_text(&crate::context::normalize_whitespace(
        &text.chars().take(10_000).collect::<String>(),
    ))
    .replace(['\u{2018}', '\u{2019}', '\u{02bc}'], "'")
    .trim_end_matches([
        ' ', '.', '!', '?', '\u{2026}', ':', ';', ',', '؟', '。', '！', '？',
    ])
    .to_owned()
}

fn soft404_heading_signal(text: &str, extra: &Value) -> Option<String> {
    static BRAND_SEPARATORS: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"\s*[|·–—]\s*|\s+-\s+|:\s+").expect("valid title separator expression")
    });
    BRAND_SEPARATORS
        .split(text)
        .map(soft404_normalize)
        .find(|segment| {
            !segment.is_empty()
                && ([
                    "404",
                    "page not found",
                    "not found",
                    "error 404",
                    "404 error",
                    "404 not found",
                    "404 page not found",
                    "this page could not be found",
                    "oops! that page can't be found",
                ]
                .contains(&segment.as_str())
                    || SOFT_404_PHRASES
                        .iter()
                        .any(|(_, heading, _)| *heading == segment.as_str())
                    || extra
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .any(|phrase| soft404_normalize(phrase) == *segment))
        })
}

fn soft404_primary_content(document: &scraper::Html) -> (String, String, bool, Option<usize>) {
    use scraper::{ElementRef, Selector};
    use std::sync::LazyLock;

    static PRIMARY: LazyLock<Selector> =
        LazyLock::new(|| Selector::parse("main,[role=main]").unwrap());
    static BODY: LazyLock<Selector> = LazyLock::new(|| Selector::parse("body").unwrap());
    static EXCLUDED: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("script,style,noscript,template,nav,footer,aside,[hidden],[aria-hidden=true i],[role=navigation],[role=banner],[role=contentinfo],[role=complementary],.nav,.navigation,.footer,.sidebar,.site-header").unwrap()
    });
    static BLOCKS: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("address,article,blockquote,dd,details,div,dt,figcaption,figure,form,li,p,pre,section,summary,td,th").unwrap()
    });
    static MEDIA: LazyLock<Selector> = LazyLock::new(|| {
        Selector::parse("img[src],img[srcset],video,audio,svg[aria-label],iframe[src],input,textarea,select,button").unwrap()
    });

    let visible = |element: ElementRef<'_>| {
        std::iter::once(element)
            .chain(element.ancestors().filter_map(ElementRef::wrap))
            .all(|ancestor| !EXCLUDED.matches(&ancestor))
    };
    let Some(root) = document
        .select(&PRIMARY)
        .find(|e| visible(*e))
        .or_else(|| document.select(&BODY).find(|e| visible(*e)))
    else {
        return (String::new(), String::new(), false, None);
    };
    let mut h1 = String::new();
    let mut body = String::new();
    let mut block = root.id();
    let mut primary_heading = None;
    let mut heading_offset = None;
    let mut has_other_content = false;
    for node in root.descendants() {
        let (text, line_break, media) = match node.value().as_text() {
            Some(text) => (Some(text), false, false),
            None => {
                let Some(element) = ElementRef::wrap(node) else {
                    continue;
                };
                match element.value().name() {
                    "br" => (None, true, false),
                    "img" | "video" | "audio" | "svg" | "iframe" | "input" | "textarea"
                    | "select" | "button" => (None, false, MEDIA.matches(&element)),
                    _ => continue,
                }
            }
        };
        if text.is_none() && !line_break && !media {
            continue;
        }
        let mut next_block = None;
        let mut heading = None;
        let mut quoted = false;
        let mut section_header = false;
        let mut local_section = root.value().name() != "body";
        let muted = std::iter::once(node)
            .chain(node.ancestors())
            .filter_map(ElementRef::wrap)
            .take_while(|ancestor| ancestor.id() != root.id())
            .any(|ancestor| {
                let name = ancestor.value().name();
                section_header |= name == "header";
                local_section |= matches!(name, "article" | "section");
                quoted |= matches!(name, "blockquote" | "q" | "pre" | "code");
                if heading.is_none() && matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                    heading = Some((ancestor.id(), name == "h1"));
                }
                if next_block.is_none() && BLOCKS.matches(&ancestor) {
                    next_block = Some(ancestor.id());
                }
                EXCLUDED.matches(&ancestor)
            });
        if muted || section_header && !local_section {
            continue;
        }
        has_other_content |= media
            || heading.is_none_or(|(_, is_h1)| !is_h1)
                && text.is_some_and(|t| !t.trim().is_empty());
        if quoted {
            // A quoted example is useful content, but not a page error signal.
            continue;
        }
        if let Some((id, is_h1)) = heading {
            if let Some(text) = text.filter(|_| is_h1)
                && (primary_heading == Some(id)
                    || primary_heading.is_none() && !text.trim().is_empty())
            {
                primary_heading = Some(id);
                heading_offset.get_or_insert(body.len());
                h1.push_str(text);
            }
            // Never count a heading a second time as primary prose.
            continue;
        }
        let next_block = next_block.unwrap_or(root.id());
        if line_break || next_block != block {
            body.push(' ');
        }
        if let Some(text) = text {
            body.push_str(text);
        }
        block = next_block;
    }
    (
        h1.trim().to_owned(),
        body,
        has_other_content,
        heading_offset,
    )
}

/// Compare collected identities, never probe an invented alternate URL.
fn slash_variant(c: &Context) -> Option<Value> {
    let mut other = c.url.clone();
    other.set_fragment(None);
    let path = other.path();
    if path == "/" || path.ends_with("//") {
        return None;
    }
    let alternate = path
        .strip_suffix('/')
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{path}/"));
    other.set_path(&alternate);
    let peer = c.lookup_peer(crate::peers::Identity::Document, other.as_str())?;
    if c.status != 200 || peer["statusCode"] != 200 || !page_is_observed(c, &peer) {
        return None;
    }
    let current = c.lookup_peer(
        crate::peers::Identity::Document,
        &crate::peers::document(c.url.as_str()),
    )?;
    let canonical = page_can(c, &current);
    let second = page_can(c, &peer);
    let common = canonical.is_some() && canonical == second;
    let redirected = original_response_status(&current) != Some(200)
        || original_response_status(&peer) != Some(200);
    let text = |doc: &scraper::Html| {
        Context::main_text_from_document(doc)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let body = text(&c.document);
    let identical = !body.is_empty() && body == text(&page_doc(c, &peer));
    let duplicate = !redirected && identical && (common || body.chars().count() >= 80);
    Some(
        json!({"urls":[c.url,other],"canonicalTargets":[canonical,second],
        "redirectChains":[current["redirectChain"],peer["redirectChain"]],
        "discoverySources":[current["discoverySources"],peer["discoverySources"]],
        "samePrimaryText":identical,"sharedCanonical":common,"potentialDuplicate":duplicate,
        "relationship":if redirected {"redirected"} else if duplicate {"potential-duplicate"}else{"inconclusive"}}),
    )
}

fn technical_slashes(c: &Context, o: &mut Vec<Value>) {
    if !c.rule_enabled("technical-trailing-slash") {
        return;
    }
    let mut forms: Vec<(String, bool, bool)> = Vec::new();
    for l in c.links.iter().filter(|l| l.is_internal) {
        if let Ok(u) = Url::parse(&l.href) {
            let p = u.path();
            if p == "/" || re(r"\.\w+$").is_match(p) || p == c.url.path() {
                continue;
            }
            let k = p.trim_end_matches('/').to_string();
            if let Some(entry) = forms.iter_mut().find(|f| f.0 == k) {
                if p.ends_with('/') {
                    entry.1 = true;
                } else {
                    entry.2 = true;
                }
            } else {
                forms.push((k, p.ends_with('/'), !p.ends_with('/')));
            }
        }
    }
    let with: Vec<_> = forms
        .iter()
        .filter(|v| v.1)
        .map(|v| format!("{}/", v.0))
        .collect();
    let without: Vec<_> = forms.iter().filter(|v| v.2).map(|v| v.0.clone()).collect();
    let conflict: Vec<_> = forms
        .iter()
        .filter(|v| v.1 && v.2)
        .map(|v| v.0.clone())
        .collect();
    let mut d = json!({"url":c.url.as_str(),"currentHasTrailingSlash":c.url.path().len()>1&&c.url.path().ends_with('/'),"withSlashCount":with.len(),"withoutSlashCount":without.len(),"dominantStyle":if with.is_empty()&&!without.is_empty(){"without-slash"}else if without.is_empty()&&!with.is_empty(){"with-slash"}else{"mixed"},"sampleWithSlash":with.iter().take(3).collect::<Vec<_>>(),"sampleWithoutSlash":without.iter().take(3).collect::<Vec<_>>()});
    if let Some(evidence) = slash_variant(c) {
        d["variant"] = evidence;
        if d["variant"]["potentialDuplicate"] == true {
            let mut row = warn(
                "technical-trailing-slash",
                "Potential duplicate slash variants share primary content. Review canonical targets and internal links.",
                d,
            );
            row["advisory"] = json!(true);
            o.push(row);
            return;
        }
    }
    o.push(if conflict.is_empty(){pass("technical-trailing-slash",if with.len()+without.len()==0{"Trailing slash usage is consistent (no internal paths to analyze)".into()}else{format!("Each internal path is linked in one form ({} with a trailing slash, {} without)",with.len(),without.len())},d)}else{d["conflictingPaths"]=json!(conflict.iter().take(10).collect::<Vec<_>>());d["recommendation"]=json!("Link each page in the form the server serves, and redirect the other form to it");warn("technical-trailing-slash",format!("{} path(s) linked both with and without a trailing slash: {}",conflict.len(),conflict.iter().take(3).cloned().collect::<Vec<_>>().join(", ")),d)});
}
fn robots_file_valid(url: &str, content: &str) -> Value {
    let id = "technical-robots-txt-valid";
    let mut agents = Vec::new();
    let mut sitemaps = Vec::new();
    let mut issues = Vec::new();
    let mut has_directives = false;
    let mut directives_outside_group = 0;
    for (index, line) in
        crate::crawler::robots_lines(content.trim_start_matches('\u{feff}')).enumerate()
    {
        let line = line
            .split_once('#')
            .map_or(line, |(record, _)| record)
            .trim();
        if line.is_empty() {
            continue;
        }
        let number = index + 1;
        let Some((key, value)) = line.split_once(':') else {
            issues.push(format!(
                "Line {number}: Invalid format (no colon found): \"{line}\""
            ));
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        match key.as_str() {
            "user-agent" if value.is_empty() => {
                issues.push(format!("Line {number}: User-agent has no value"));
            }
            "user-agent" if !crate::crawler::valid_robots_product_token(value) => {
                issues.push(format!(
                    "Line {number}: Invalid User-agent product token {value:?}"
                ));
            }
            "user-agent" => agents.push(value),
            "allow" | "disallow" => {
                has_directives = true;
                if agents.is_empty() {
                    directives_outside_group += 1;
                    issues.push(format!("Line {number}: {key} directive before User-agent"));
                }
            }
            "sitemap" if value.is_empty() => {
                issues.push(format!("Line {number}: Sitemap directive has no URL"));
            }
            "sitemap" => {
                sitemaps.push(value);
                if crate::sitemap::sitemap_location(value).is_none() {
                    issues.push(format!(
                        "Line {number}: Sitemap requires an absolute HTTP or HTTPS URL"
                    ));
                }
            }
            "crawl-delay" | "host" | "clean-param" | "request-rate" | "visit-time" | "noindex" => {}
            _ => issues.push(format!("Line {number}: Unknown directive \"{key}\"")),
        }
    }
    if has_directives && agents.is_empty() {
        issues.insert(0, "No User-agent directive found".into());
        fail(
            id,
            "robots.txt has Allow or Disallow rules outside a User-agent group",
            json!({"url":url,"issues":issues,"directivesOutsideGroup":directives_outside_group}),
        )
    } else if issues.is_empty() {
        pass(
            id,
            "robots.txt has valid syntax",
            json!({"url":url,"userAgents":agents,"sitemapUrls":sitemaps,"hasDirectives":has_directives,"directivesOutsideGroup":directives_outside_group}),
        )
    } else {
        warn(
            id,
            format!("robots.txt has {} syntax issue(s)", issues.len()),
            json!({"url":url,"issues":issues,"userAgents":agents,"sitemapUrls":sitemaps,"directivesOutsideGroup":directives_outside_group}),
        )
    }
}

fn technical_probe(c: &Context, url: &str) -> anyhow::Result<crate::context::FetchedPage> {
    c.fetcher.request(
        url,
        crate::context::RequestOptions {
            timeout_ms: Some(30_000),
            retry_rate_limits: false,
            ..Default::default()
        },
    )
}
fn probe_unavailable(status: u16) -> bool {
    matches!(status, 0 | 408 | 429 | 500..=599)
}
fn technical_sitemap(
    c: &Context,
    inventory: &Value,
    robots: Option<&str>,
    robots_url: &str,
    sitemap_url: &str,
    o: &mut Vec<Value>,
) {
    let list = |key| {
        inventory[key]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let documents = list("documents");
    let gaps = list("gaps");
    let issues = list("issues");
    let declarations = robots
        .map(crate::sitemap::parse_sitemap_declarations)
        .unwrap_or_default();
    let mut locations = declarations
        .iter()
        .filter_map(|decl| crate::sitemap::sitemap_location(decl))
        .map(String::from)
        .chain(
            issues
                .iter()
                .filter_map(|issue| issue["recoveredUrl"].as_str().map(str::to_owned)),
        )
        .collect::<Vec<_>>();
    if locations.is_empty()
        || gaps
            .iter()
            .chain(documents)
            .any(|doc| doc["url"] == sitemap_url)
    {
        locations.push(sitemap_url.to_owned());
    }
    locations = unique(locations);
    let known_defect = |issue: &Value| {
        matches!(
            issue["kind"].as_str(),
            Some(
                "invalid"
                    | "too-large"
                    | "invalid-location"
                    | "invalid-element"
                    | "circular-index"
                    | "nested-index"
            )
        )
    };
    if c.rule_enabled("technical-sitemap-exists") {
        let id = "technical-sitemap-exists";
        let found = documents
            .iter()
            .filter_map(|document| document["url"].as_str())
            .filter(|url| locations.iter().any(|location| location == *url))
            .collect::<Vec<_>>();
        let details = json!({"foundSitemaps":found,"checkedLocations":locations});
        o.push(if !found.is_empty() {
            pass(
                id,
                format!("Sitemap found: {} sitemap(s) accessible", found.len()),
                details,
            )
        } else if gaps.iter().any(known_defect) {
            fail(
                id,
                "No usable sitemap document was found at the checked locations",
                details,
            )
        } else if gaps.is_empty() || gaps.iter().any(|gap| !crate::sitemap::sitemap_absent(gap)) {
            not_measured(
                id,
                "Could not verify whether a sitemap is accessible",
                details,
                "could-not-verify",
            )
        } else if declarations.is_empty() {
            fail(
                id,
                "No sitemap.xml found at default location and no sitemap referenced in robots.txt",
                details,
            )
        } else {
            warn(
                id,
                format!(
                    "Sitemap referenced in robots.txt but not accessible (checked {} locations)",
                    locations.len()
                ),
                details,
            )
        });
    }
    let id = "technical-sitemap-valid";
    if !c.rule_enabled(id) {
        return;
    }
    fn message(issue: &Value) -> &str {
        match issue["kind"].as_str() {
            Some("invalid-declaration") => {
                "robots.txt declares a sitemap without an absolute HTTP or HTTPS URL"
            }
            Some("missing-namespace") => {
                "Missing sitemap namespace (xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\")"
            }
            Some("invalid-location") => {
                "Expected one absolute HTTP or HTTPS <loc> per sitemap entry"
            }
            Some("invalid-lastmod") => "An index entry contains an invalid lastmod value",
            Some("too-many-entries") => "A sitemap exceeds the 50,000-entry protocol limit",
            Some("too-large") => "A sitemap exceeds the 50 MiB uncompressed limit",
            Some("empty") => "Sitemap contains no entries",
            Some("circular-index") => "A sitemap index contains a circular reference",
            Some("nested-index") => "A sitemap index references another index",
            Some("invalid") => issue["reason"]
                .as_str()
                .unwrap_or("Sitemap has invalid XML structure"),
            _ => "Sitemap validation is incomplete",
        }
    }
    let gap_summary = crate::sitemap::describe_sitemap_gaps(gaps);
    let mut examples = Vec::new();
    for kind in [
        "fetch-failed",
        "policy-blocked",
        "partial-response",
        "invalid",
    ] {
        let matching = || {
            gaps.iter()
                .filter(|gap| gap["kind"] == kind && gap["url"].is_string())
        };
        if let Some(gap) = matching()
            .find(|gap| gap["status"].is_u64())
            .or_else(|| matching().next())
        {
            let url = gap["url"].as_str().unwrap_or_default();
            let label = match kind {
                "policy-blocked" => "Blocked by crawl policy",
                "partial-response" => "Partial response",
                "invalid" => "Invalid XML",
                _ => "Sitemap retrieval failed",
            };
            let status = gap["status"]
                .as_u64()
                .map(|code| format!(" (HTTP {code})"))
                .unwrap_or_default();
            examples.push(format!("{label}: {url}{status}"));
        }
    }
    let confirmed = gaps
        .iter()
        .filter(|issue| known_defect(issue))
        .chain(issues)
        .collect::<Vec<_>>();
    let mut summary = Vec::new();
    let mut issue_types = HashSet::new();
    for issue in &confirmed {
        if issue_types.insert(message(issue)) {
            summary.push(message(issue).to_owned());
        }
    }
    if !gap_summary.is_empty() {
        summary.push(gap_summary);
    }
    summary.extend(examples);
    let explanation = if summary.is_empty() {
        String::new()
    } else {
        format!(". {}", summary.join(". "))
    };
    let first = documents.first();
    let index = first.is_some_and(|doc| doc["isIndex"] == true);
    let count = first
        .map(|doc| {
            if index {
                &doc["sitemapCount"]
            } else {
                &doc["urlCount"]
            }
        })
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let url = first
        .and_then(|doc| doc["url"].as_str())
        .or_else(|| confirmed.first().and_then(|issue| issue["url"].as_str()))
        .unwrap_or(sitemap_url);
    let mut details = json!({"url":url,"isSitemapIndex":index,"urlCount":count});
    if !confirmed.is_empty() {
        details["issues"] = json!(
            confirmed
                .iter()
                .take(10)
                .map(|issue| message(issue))
                .collect::<Vec<_>>()
        );
        details["issueExamples"] = json!(confirmed.iter().take(10).collect::<Vec<_>>());
        details["issueCount"] = json!(confirmed.len());
    }
    if !gaps.is_empty() {
        details["sitemapGaps"] = json!(gaps.iter().take(10).collect::<Vec<_>>());
    }
    let mut recommendations = Vec::new();
    if !confirmed.is_empty() {
        recommendations.push("Correct the reported sitemap XML or declaration issues.");
    }
    if gaps
        .iter()
        .any(|gap| gap["kind"] == "fetch-failed" || gap["kind"] == "partial-response")
    {
        recommendations.push("Restore complete responses for the listed sitemap URLs, or remove obsolete references.");
    }
    if gaps.iter().any(|gap| gap["kind"] == "policy-blocked") {
        recommendations.push(
            "Check whether the intended sitemap URLs should be accessible under the crawl policy.",
        );
    }
    if !recommendations.is_empty() {
        details["recommendation"] = json!(recommendations.join(" "));
    }
    if inventory["complete"] == false {
        details["inventoryComplete"] = json!(false);
    }
    o.push(
        if confirmed.iter().any(|issue| {
            matches!(
                issue["kind"].as_str(),
                Some(
                    "invalid"
                        | "too-large"
                        | "too-many-entries"
                        | "circular-index"
                        | "nested-index"
                        | "empty"
                )
            )
        }) {
            fail(
                id,
                format!(
                    "Sitemap validation confirmed {} issue(s){explanation}",
                    confirmed.len()
                ),
                details,
            )
        } else if !confirmed.is_empty() {
            warn(
                id,
                format!(
                    "Sitemap validation found {} issue(s){explanation}",
                    confirmed.len()
                ),
                details,
            )
        } else if !documents.is_empty() && inventory["complete"] == true {
            pass(
                id,
                format!(
                    "All {} observed sitemap document(s) have valid XML structure and locations",
                    documents.len()
                ),
                details,
            )
        } else {
            details["checkedUrls"] = json!([sitemap_url, robots_url]);
            not_measured(
                id,
                format!("Sitemap validation could not verify the complete inventory{explanation}"),
                details,
                "could-not-verify",
            )
        },
    );
}

fn amp_pairing(c: &Context) -> Value {
    const ID: &str = "technical-amp-pairing";
    let Some(href) = c.attr("head link[rel~=amphtml i][href]", "href") else {
        return not_measured(ID, "No AMP version declared", Value::Null, "not-applicable");
    };
    let page_url = c.document_url();
    let Some(url) = http_target(&page_url, &href) else {
        return fail(
            ID,
            format!("The amphtml URL cannot be resolved: {href}"),
            json!({"ampHref":href}),
        );
    };
    let fetched = match technical_probe(c, url.as_str()) {
        Ok(page) => page,
        Err(error) => {
            return not_measured(
                ID,
                format!("The AMP page could not be checked: {error}"),
                json!({"ampUrl":url.as_str()}),
                "could-not-verify",
            );
        }
    };
    if probe_unavailable(fetched.status) {
        return not_measured(
            ID,
            format!("The AMP page temporarily returned HTTP {}", fetched.status),
            json!({"ampUrl":url.as_str(),"status":fetched.status}),
            "could-not-verify",
        );
    }
    if !(200..300).contains(&fetched.status) {
        return fail(
            ID,
            format!("The AMP page {url} does not load (HTTP {})", fetched.status),
            json!({"ampUrl":url.as_str(),"status":fetched.status}),
        );
    }
    let Ok(_lease) = c.admit_probe(&fetched) else {
        return not_measured(
            ID,
            "AMP parser memory exhausted",
            Value::Null,
            "could-not-verify",
        );
    };
    let amp_url = fetched.url.clone();
    let amp = Context::from_page(fetched, c.fetcher.clone());
    let canonical = amp
        .attr("head link[rel~=canonical i][href]", "href")
        .and_then(|href| http_target(&amp_url, &href));
    let excluded = noindex(&amp);
    let mut details = json!({"ampUrl":url.as_str(),"ampCanonical":canonical.as_ref().map(Url::as_str),"ampNoindex":excluded});
    if canonical
        .as_ref()
        .is_some_and(|target| same_page(target, &page_url))
    {
        if excluded {
            details["recommendation"] = json!(
                "Review the AMP page's noindex directive if this page should appear in search."
            );
            warn(
                ID,
                "The AMP canonical is correct, but the AMP page declares noindex",
                details,
            )
        } else {
            pass(
                ID,
                "The AMP page loads and names this page as its canonical",
                details,
            )
        }
    } else if !excluded
        && canonical
            .as_ref()
            .is_some_and(|target| same_page(target, &amp_url))
    {
        details["recommendation"] = json!(format!("Set the AMP page's canonical to {page_url}."));
        warn(
            ID,
            format!("The AMP page {url} is indexable on its own: it names itself as canonical"),
            details,
        )
    } else {
        details["recommendation"] = json!(format!(
            "Add <link rel=\"canonical\" href=\"{page_url}\"> to the AMP page."
        ));
        fail(
            ID,
            format!("The AMP page {url} does not name this page as its canonical"),
            details,
        )
    }
}

fn technical_network(c: &Context, o: &mut Vec<Value>) {
    let base = c.url.origin().ascii_serialization();
    let effective_origin = c.document_url().origin().ascii_serialization();
    let robots_url = format!("{effective_origin}/robots.txt");
    let sm_url = format!("{effective_origin}/sitemap.xml");
    let needs_sitemap =
        c.any_rule_enabled(&["technical-sitemap-exists", "technical-sitemap-valid"]);
    let needs_robots = needs_sitemap
        || c.any_rule_enabled(&["technical-robots-txt-exists", "technical-robots-txt-valid"]);
    let robots = (needs_robots
        && c.sitemap_inventory.is_none()
        && c.robots_response_status.is_none()
        && c.robots_txt.is_none())
    .then(|| technical_probe(c, &robots_url));
    let status = c
        .robots_response_status
        .or_else(|| {
            robots
                .as_ref()
                .and_then(|response| response.as_ref().ok())
                .map(|page| page.status)
        })
        .unwrap_or_else(|| if c.robots_txt.is_some() { 200 } else { 0 });
    let robots_body = c.robots_txt.as_deref().or_else(|| {
        robots
            .as_ref()
            .and_then(|response| response.as_ref().ok())
            .filter(|page| page.status == 200)
            .map(|page| page.html.as_str())
    });
    if c.rule_enabled("technical-robots-txt-exists") {
        o.push(if status == 200 {
            pass(
                "technical-robots-txt-exists",
                "robots.txt file exists and is accessible",
                json!({"url":robots_url,"statusCode":status}),
            )
        } else if probe_unavailable(status) {
            not_measured(
                "technical-robots-txt-exists",
                "Could not verify robots.txt accessibility",
                json!({"url":robots_url,"statusCode":status}),
                "could-not-verify",
            )
        } else {
            fail(
                "technical-robots-txt-exists",
                format!("robots.txt returned HTTP {status} (expected 200)"),
                json!({"url":robots_url,"statusCode":status}),
            )
        });
    }
    if c.rule_enabled("technical-robots-txt-valid") {
        let id = "technical-robots-txt-valid";
        o.push(match robots_body {
            Some(body) => robots_file_valid(&robots_url, body),
            None => not_measured(
                id,
                format!("robots.txt syntax could not be checked (HTTP {status})"),
                json!({"url":robots_url,"statusCode":status,"error":robots.as_ref().and_then(|result| result.as_ref().err()).map(ToString::to_string)}),
                "could-not-verify",
            ),
        });
    }
    if needs_sitemap {
        if let Some(inventory) = c.sitemap_inventory.as_deref() {
            technical_sitemap(c, inventory, robots_body, &robots_url, &sm_url, o);
        } else {
            let mut retained = c
                .capture_lease
                .as_ref()
                .map(|lease| crate::resource::OwnedDocument::new(lease.budget.clone()))
                .unwrap_or_default();
            let inventory = crate::sitemap::fetch_indexed(
                &c.fetcher,
                c.document_url().as_str(),
                robots_body,
                &mut retained,
            )
            .map(|mut inventory| {
                crate::sitemap::note_robots_status(&mut inventory, Some(status));
                inventory.content = None;
                serde_json::to_value(inventory).unwrap_or(Value::Null)
            })
            .unwrap_or_else(|error| {
                let _ = c.reserve_tree("sitemap", || Err(error));
                Value::Null
            });
            technical_sitemap(c, &inventory, robots_body, &robots_url, &sm_url, o);
        }
    }
    if c.rule_enabled("technical-www-redirect") {
        o.push(www_redirect(c));
    }
    if c.rule_enabled("technical-404-page") {
        let test_url = format!(
            "{base}/seo-audit-test-nonexistent-page-{:016x}",
            rand::random::<u64>()
        );
        o.push(match technical_probe(c, &test_url) {
            Err(error) => not_measured(
                "technical-404-page",
                format!("Failed to test 404 page: {error}"),
                json!({"testUrl":test_url,"error":error.to_string()}),
                "could-not-verify",
            ),
            Ok(r)=>{let s=r.redirect_chain.first().and_then(|p|p["statusCode"].as_u64()).unwrap_or(r.status as u64);if matches!(s, 401 | 403) || u16::try_from(s).is_ok_and(probe_unavailable) {
                not_measured("technical-404-page", format!("Could not verify the not-found response (HTTP {s})"),
                    json!({"testUrl":test_url,"statusCode":s}), "could-not-verify")
            } else if s==200{fail("technical-404-page","Non-existent page returned 200 instead of 404 (soft 404 issue)",json!({"testUrl":test_url,"statusCode":s,"issue":"Soft 404 - returns 200 for non-existent pages"}))}else if (300..400).contains(&s){warn("technical-404-page",format!("Non-existent page redirects ({s}) instead of returning 404"),json!({"testUrl":test_url,"statusCode":s,"issue":"Redirect on 404 - may cause crawl issues"}))}else if s!=404{warn("technical-404-page",format!("Non-existent page returned {s} instead of 404"),json!({"testUrl":test_url,"statusCode":s}))}else{
let Ok(_lease) = c.admit_probe(&r) else { return };
let lower=r.html.to_lowercase();
let navigation=re(r#"(?i)<(nav|header|footer)[\s>]|class=["'][^"']*(nav|menu)"#).is_match(&r.html);let error_document = scraper::Html::parse_document(&r.html);
let english = crate::context::english_document(&error_document);
let known_server_text = lower.contains("the requested url was not found on this server");
if !english && !known_server_text {
    let details = json!({"testUrl":test_url,"statusCode":s,"hasNavigation":navigation});
    if navigation {
        pass("technical-404-page", "The observed HTTP 404 response provides navigation", details)
    } else {
        not_measured("technical-404-page",
            "HTTP 404 is correct; localized error-page content could not be assessed",
            details, "could-not-verify")
    }
} else {
let substantial=jslen(re(r"\s+").replace_all(&re("<[^>]*>").replace_all(&r.html," ")," ").trim())>500;let helpful=["nav","menu","header","footer","search","home","homepage","go back","return","sorry","oops","looking for","help","contact"].iter().filter(|s|lower.contains(**s)).count();let default=["apache","not found","the requested url","was not found on this server","nginx","internet information services","iis","error 404","404 error","404 not found","page not found","file not found","not found"].iter().any(|s|lower.contains(s));let custom=(navigation||substantial||helpful>=3)&&!(default&&!navigation&&!substantial);let mut indicators=Vec::new();let mut issues:Vec<String>=Vec::new();if navigation{indicators.push("Has navigation elements".into());}else{issues.push("Missing navigation elements".into());}
if substantial{indicators.push("Has substantial content".into());}else{issues.push("Limited content on error page".into());}
if helpful>=3{indicators.push(format!("Has {helpful} helpful content indicators"));}
if re(r"(?i)<title[^>]*>[^<]+</title>").is_match(&r.html){indicators.push("Has title tag".into());}
if default&&!navigation&&!substantial{issues.push("Appears to be a default server error page".into());}
if helpful<2{issues.push("Missing helpful content (search, suggestions, contact info)".into());}let d=json!({"testUrl":test_url,"statusCode":s,"isCustom":custom,"hasNavigation":navigation,"hasHelpfulContent":helpful>=2,"indicators":indicators,"issues":issues});if custom{pass("technical-404-page","Site has a custom 404 page with proper navigation and content",d)}else if navigation||helpful>=2{warn("technical-404-page","404 page exists but could be improved",d)}else{fail("technical-404-page","404 page appears to be a default server error page",d)}}}}});
    }
    if c.rule_enabled("technical-amp-pairing") {
        o.push(amp_pairing(c));
    }
}
fn www_redirect(c: &Context) -> Value {
    let id = "technical-www-redirect";
    let Some(domain) = c.url.domain() else {
        return not_measured(
            id,
            "A literal IP address has no www hostname variant",
            json!({"host":c.url.host_str()}),
            "not-applicable",
        );
    };
    let bare_host = domain.strip_prefix("www.").unwrap_or(domain);
    let www_host = format!("www.{bare_host}");
    let mut www = c.url.clone();
    let mut bare = c.url.clone();
    if www.set_host(Some(&www_host)).is_err() || bare.set_host(Some(bare_host)).is_err() {
        return not_measured(
            id,
            "Could not construct both hostname variants",
            json!({"host":domain}),
            "could-not-verify",
        );
    }

    let fetch_variant = |url: &Url| {
        c.fetcher
            .request(
                url.as_str(),
                crate::context::RequestOptions {
                    retry_rate_limits: false,
                    ..Default::default()
                },
            )
            .ok()
    };
    let www_page = fetch_variant(&www);
    let bare_page = fetch_variant(&bare);
    let initial_status = |page: &crate::context::FetchedPage| {
        page.redirect_chain
            .first()
            .and_then(|hop| hop["statusCode"].as_u64())
            .unwrap_or(u64::from(page.status))
    };
    let mut details = json!({
        "url":c.url.as_str(),
        "wwwUrl":www.as_str(),
        "nonWwwUrl":bare.as_str(),
        "currentIsWww":domain == www_host,
        "canonicalHostname":canonical(c)
            .and_then(|href| c.document_url().join(&href).ok())
            .and_then(|url| url.host_str().map(str::to_owned)),
        "wwwStatus":www_page.as_ref().map(|page| page.status).unwrap_or(0),
        "nonWwwStatus":bare_page.as_ref().map(|page| page.status).unwrap_or(0),
        "wwwInitialStatus":www_page.as_ref().map(initial_status),
        "nonWwwInitialStatus":bare_page.as_ref().map(initial_status),
        "wwwFinalUrl":www_page.as_ref().map(|page| page.url.as_str()),
        "nonWwwFinalUrl":bare_page.as_ref().map(|page| page.url.as_str()),
    });
    let (Some(www_page), Some(bare_page)) = (&www_page, &bare_page) else {
        return not_measured(
            id,
            "Could not verify both www and non-www destinations",
            details,
            "could-not-verify",
        );
    };
    let www_final = www_page.url.domain();
    let bare_final = bare_page.url.domain();
    let both_ok = [www_page.status, bare_page.status]
        .into_iter()
        .all(|status| (200..300).contains(&status));
    let designated = if www_final == Some(bare_host) && bare_final == Some(bare_host) {
        Some((bare_host, www_page))
    } else if www_final == Some(www_host.as_str()) && bare_final == Some(www_host.as_str()) {
        Some((www_host.as_str(), bare_page))
    } else {
        None
    };

    if let Some((preferred, alternate)) = designated.filter(|_| both_ok) {
        details["preferredHost"] = json!(preferred);
        details["alternateRedirectStatus"] = json!(initial_status(alternate));
        return if matches!(initial_status(alternate), 301 | 308) {
            pass(
                id,
                format!("Both hostname variants resolve to {preferred}"),
                details,
            )
        } else {
            details["recommendation"] =
                json!("Use a permanent redirect if this is the preferred hostname.");
            warn(
                id,
                format!("The alternate hostname uses a temporary redirect to {preferred}"),
                details,
            )
        };
    }

    details["recommendation"] =
        json!("Choose one preferred hostname and redirect the alternate hostname to it.");
    if both_ok && www_final == Some(www_host.as_str()) && bare_final == Some(bare_host) {
        fail(
            id,
            "Both www and non-www independently serve this page",
            details,
        )
    } else {
        warn(
            id,
            "The two hostname variants could not be confirmed to converge on either variant",
            details,
        )
    }
}
pub(crate) fn redirect_loop_result(chain: &[Value]) -> Value {
    let id = "redirect-loop";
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

fn redirects(c: &Context, o: &mut Vec<Value>) {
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
    for p in ["page", "p", "pg", "offset", "start", "paged"] {
        if re(&format!(r"(?i)[?&]{p}=\d+")).is_match(c.url.as_str()) {
            return Some(format!("?{p}=N"));
        }
    }
    if re(r"(?i)/page/\d+/?$").is_match(c.url.as_str()) {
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
fn pagination_url(c: &Context, href: &str) -> Option<Url> {
    if href.trim().is_empty() || href.trim_start().starts_with('#') {
        return None;
    }
    c.document_url()
        .join(href)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
}

fn crawl(c: &Context, o: &mut Vec<Value>) {
    let next = c.attr("link[rel~=next i]", "href");
    let prev = c.attr("link[rel~=prev i]", "href");
    let has = next.is_some() || prev.is_some();
    let url = c.url.as_str();
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    let mut loops = Vec::new();
    for (rel, href) in [("next", &next), ("prev", &prev)] {
        if let Some(h) = href {
            if let Some(u) = pagination_url(c, h) {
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
    o.push(if has{pass("crawl-pagination-orphaned","Paginated page has rel=\"next\" and/or rel=\"prev\" links",json!({"hasNext":next.is_some(),"hasPrev":prev.is_some(),"nextHref":next,"prevHref":prev}))}else if let Some(label)=&label{warn("crawl-pagination-orphaned",format!("URL appears paginated ({label}) but is missing rel=\"next\"/\"prev\" link tags"),json!({"url":url,"matchedPattern":label,"hasPaginationLinks":false,"impact":"Search engines may not understand the pagination series without rel=\"next\"/\"prev\"","recommendation":"Add <link rel=\"next\"> and/or <link rel=\"prev\"> to declare the pagination relationship"}))}else{pass("crawl-pagination-orphaned","Page does not appear to be paginated",json!({"isPaginated":false,"hasPaginationLinks":false}))});
    let pi = pagination_info(&c.url);
    let can = preferred_canonical(c).map(|(base, href)| declared_canonical_target(&base, &href));
    o.push(if pi.is_none()&&!has{pass("crawl-pagination-canonical","Page does not appear to be paginated",json!({"isPaginated":false,"hasPaginationLinks":false}))}else{let mut d=json!({"isPaginated":pi.is_some(),"hasPrevLink":prev.is_some(),"hasNextLink":next.is_some(),"canonical":can,"currentUrl":url});if let Some((n,p))=&pi{d["pageNumber"]=json!(n);d["paginationMethod"]=json!(p);}
if let Some(can)=&can{if same_resource(can,url){pass("crawl-pagination-canonical","Paginated page has self-referencing canonical (correct)",d)}else{let cp=Url::parse(can).ok().and_then(|u|pagination_info(&u));if pi.as_ref().is_some_and(|p|p.0>1)&&cp.as_ref().is_none_or(|p|p.0==1){d["issue"]=json!("Page 2 and later canonicalize to page 1, so search engines may drop them and miss the items they list");d["recommendation"]=json!("Each paginated page should have a self-referencing canonical");fail("crawl-pagination-canonical",format!("Paginated page {} canonicalizes to page 1 (incorrect)",pi.as_ref().unwrap().0),d)}else{d["recommendation"]=json!("Verify this is intentional; typically each paginated page should self-reference");warn("crawl-pagination-canonical","Paginated page canonical does not match current URL",d)}}}else{d["recommendation"]=json!("Add a self-referencing canonical tag to this paginated page");warn("crawl-pagination-canonical","Paginated page is missing canonical tag",d)}});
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
            let n = pagination_url(c, next);
            let p = pagination_url(c, prev);
            match (n, p) {
                (Some(n), Some(p)) => {
                    let mut d = json!({"currentUrl":c.url.as_str(),"nextHref":next,"prevHref":prev,"resolvedNext":n.as_str(),"resolvedPrev":p.as_str()});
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
fn crawl_robots(c: &Context, o: &mut Vec<Value>) {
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
fn date_parse(s: &str) -> Option<jiff::Timestamp> {
    crate::engine::parse_timestamp(s).or_else(|| {
        let date = jiff::civil::Date::strptime("%Y-%m-%d", s).ok()?;
        jiff::tz::Offset::UTC.to_timestamp(date.at(0, 0, 0, 0)).ok()
    })
}
fn page_doc(c: &Context, p: &Value) -> crate::context::PeerDocument {
    c.peer_html(p).unwrap_or_default().into_document()
}
fn page_can(c: &Context, p: &Value) -> Option<String> {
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

fn page_is_observed(c: &Context, page: &Value) -> bool {
    page_response_is_observed(page) && c.peer_has_nonblank_html(page)
}

// A fetched destination does not make the URL that redirected to it eligible.
fn original_response_status(page: &Value) -> Option<u64> {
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
        o.push(if c.sitemap_content.is_none(){not_measured("crawl-sitemap-domain","Could not find sitemap to validate",json!({"checkedUrls":[smurl,rurl]}),"could-not-verify")}else if total==0 && incomplete {not_measured("crawl-sitemap-domain","Sitemap coverage is incomplete",json!({"sitemapUrl":smurl,"isSitemapIndex":index}),"could-not-verify")}else if total==0{warn("crawl-sitemap-domain",if index{"Sitemap index contains no sitemap URLs"}else{"Sitemap contains no page URLs"},json!({"sitemapUrl":smurl,"isSitemapIndex":index}))}else{let mut d=json!({"sitemapUrl":smurl,"isSitemapIndex":index,"totalUrls":total,"expectedHostnames":acceptable,"invalidCount":invalid.len(),"invalidDomainUrls":invalid.iter().take(10).collect::<Vec<_>>()});if invalid.is_empty() && incomplete {not_measured("crawl-sitemap-domain","Not all sitemap documents could be verified",d,"could-not-verify")}else if invalid.is_empty(){pass("crawl-sitemap-domain",format!("All {} sitemap URLs belong to the expected domain",total),d)}else{let pct=invalid.len() as f64/total as f64*100.;if pct>10.{d["impact"]=json!("Search engines will ignore URLs that do not match the sitemap domain");d["recommendation"]=json!("Remove cross-domain URLs from the sitemap or fix incorrect domain formatting");fail("crawl-sitemap-domain",format!("{} of {} sitemap URLs ({pct:.1}%) have incorrect domain",invalid.len(),total),d)}else{d["recommendation"]=json!("Review and remove cross-domain URLs from the sitemap");warn("crawl-sitemap-domain",format!("{} sitemap URL(s) have different domain than expected",invalid.len()),d)}}});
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
    inbound: OnceLock<Arc<super::group3::InboundGraph>>,
    near_duplicates: Mutex<HashMap<String, Arc<super::group2::near_duplicates::RuleAnalysis>>>,
    sitemap_cross: OnceLock<SitemapCrossRows>,
    sitemap_urls: OnceLock<NormalizedSitemapUrls>,
    incoming_hreflang: OnceLock<GraphStore>,
    pub(super) international: OnceLock<GraphStore>,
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

    pub(crate) fn inbound(&self, context: &Context) -> Arc<super::group3::InboundGraph> {
        // Each edge is classified against its own document host in InboundGraph.
        Arc::clone(
            self.inbound
                .get_or_init(|| Arc::new(super::group3::InboundGraph::new(context))),
        )
    }

    pub(crate) fn near_duplicates(
        &self,
        key: String,
        build: impl FnOnce() -> super::group2::near_duplicates::RuleAnalysis,
    ) -> Arc<super::group2::near_duplicates::RuleAnalysis> {
        Arc::clone(
            self.near_duplicates
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .entry(key)
                .or_insert_with(|| Arc::new(build())),
        )
    }
}

struct CrawlLinks {
    db: GraphStore,
    targets: usize,
    has_discovery: bool,
}

fn crawl_links(c: &Context) -> Arc<CrawlLinks> {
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
    let mut d = json!({"crawledUrlCount":reached,"sitemapUrlCount":distinct,"orphanCount":orphans.len(),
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
fn crawl_cross(c: &Context, links: &CrawlLinks, o: &mut Vec<Value>) {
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
    let issues = super::site_query(c, |db| {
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
    let Ok(page) = c.fetch_url(target.as_str()) else {
        details["error"] = json!("network");
        return not_measured(
            ID,
            "Could not verify canonical URL: network",
            details,
            "could-not-verify",
        );
    };
    let mut hops = page.redirect_chain.iter().filter_map(|hop| {
        hop["statusCode"]
            .as_u64()
            .filter(|status| matches!(status, 301 | 302 | 303 | 307 | 308))
    });
    let first_redirect = hops.next();
    let count = usize::from(first_redirect.is_some()) + hops.count();
    details["redirects"] = json!(count > 0);
    details["statusCode"] = json!(first_redirect.unwrap_or(u64::from(page.status)));
    details["chainLength"] = json!(count);
    if count > 0 {
        details["finalUrl"] = json!(page.url.as_str());
    }
    if page.status >= 400 {
        if count > 0 {
            details["finalStatusCode"] = json!(page.status);
        }
        details["impact"] = json!("Canonical pointing to an error page");
        details["recommendation"] = json!("Update canonical to point to a valid URL");
        return fail(
            ID,
            format!("Canonical URL returns HTTP {}", page.status),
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
        page.url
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
mod tests {
    use super::*;

    #[test]
    fn contract_fixture_dispatch_preserves_category_order_and_evidence() {
        let c = Context::from_html(
            "https://example.test/Some-Page",
            "<title>Sample</title><h1>Sample</h1>",
        );
        let names = ["core", "url", "redirect"];
        let expected: Vec<_> = names
            .into_iter()
            .flat_map(|name| run_filtered(&c, &[name.into()]))
            .collect();
        assert!(!expected.is_empty());
        assert_eq!(
            run_filtered(&c, &["redirect".into(), "url".into(), "core".into()]),
            expected
        );
        assert_eq!(
            fail("sample", "Issue", json!({"url":"https://example.test/"})),
            json!({"ruleId":"sample","status":"fail","message":"Issue","score":0,"details":{"url":"https://example.test/"}})
        );
        assert_eq!(
            not_measured("sample", "Gap", Value::Null, "missing"),
            json!({"ruleId":"sample","status":"not-measured","message":"Gap","score":50,"weight":0,"reason":"missing"})
        );
    }

    #[test]
    fn robots_syntax_reports_invalid_product_tokens_with_values_and_lines() {
        let row = robots_file_valid(
            "https://example.test/robots.txt",
            "User-agent: Good-Bot\r\nDisallow: /private\r\nUser-agent: Other2\r\nUser-agent: Good-Bot/1.0\r\n",
        );
        assert_eq!(row["status"], "warn");
        assert_eq!(row["details"]["userAgents"], json!(["Good-Bot"]));
        assert_eq!(
            row["details"]["issues"],
            json!([
                "Line 3: Invalid User-agent product token \"Other2\"",
                "Line 4: Invalid User-agent product token \"Good-Bot/1.0\""
            ])
        );
    }

    #[test]
    fn canonical_validates_declared_targets_only() {
        let valid = |html, header: Option<&str>| {
            let mut context = Context::from_html("https://example.test/guide/page", html);
            if let Some(header) = header {
                context.headers.insert("link".into(), header.into());
            }
            let mut rows = Vec::new();
            core(&context, &mut rows);
            get(&rows, "core-canonical-valid")
        };
        assert_eq!(
            valid("<title>Guide</title>", None)["reason"],
            "not-applicable"
        );
        let relative = valid("<link rel=canonical href='../guide'>", None);
        assert_eq!(relative["status"], "pass");
        assert_eq!(
            relative["details"]["canonicalUrl"],
            "https://example.test/guide"
        );
        assert_eq!(relative["details"]["isAbsolute"], false);
        let header = valid("<title>Guide</title>", Some("</guide>; rel=canonical"));
        assert_eq!(header["status"], "pass");
        assert_eq!(header["details"]["source"], "header");
        for html in [
            "<link rel=canonical>",
            "<link rel=canonical href='mailto:support@example.test'>",
        ] {
            assert_eq!(valid(html, None)["status"], "fail");
        }
    }

    #[test]
    fn canonical_conflicts_include_all_http_link_declarations() {
        let mut context = Context::from_html(
            "https://example.test/guide",
            "<main>Guide</main><link rel=canonical href='/misplaced'>",
        );
        context.headers.insert(
            "link".into(),
            "</guide>; rel=canonical, </another>; rel=canonical".into(),
        );
        let mut rows = Vec::new();
        core(&context, &mut rows);
        assert_eq!(
            get(&rows, "core-canonical-valid")["details"]["source"],
            "header"
        );
        assert_eq!(get(&rows, "core-canonical-outside-head")["status"], "fail");
        let conflict = get(&rows, "core-canonical-conflicting");
        assert_eq!(conflict["status"], "fail");
        assert_eq!(
            conflict["details"]["headerCanonicalTargets"],
            json!(["https://example.test/guide", "https://example.test/another"])
        );
        context
            .headers
            .insert("link".into(), "</guide>; rel=canonical".into());
        rows.clear();
        core(&context, &mut rows);
        assert_eq!(get(&rows, "core-canonical-conflicting")["status"], "pass");
    }

    #[test]
    fn captured_robots_access_error_cannot_prove_absent_policy() {
        let mut context = Context::from_html("https://example.test/guide", "<title>Guide</title>");
        context.active_rule_ids = Some(HashSet::from(["crawl-indexability-conflict".into()]));
        let mut rows = Vec::new();
        context.robots_response_status = Some(403);
        crawl_robots(&context, &mut rows);
        let response = get(&rows, "crawl-indexability-conflict");
        assert_eq!(response["status"], "pass");
        assert_eq!(response["details"]["robotsHttpStatus"], 403);
        context.robots_response_status = Some(429);
        rows.clear();
        crawl_robots(&context, &mut rows);
        let response = get(&rows, "crawl-indexability-conflict");
        assert_eq!(response["reason"], "could-not-verify");
        assert!(response["details"]["isDisallowedByRobotsTxt"].is_null());
    }

    #[test]
    fn not_found_probe_retains_transport_error_as_unmeasured() {
        let mut context = Context::from_html("https://example.test/", "<title>Guide</title>");
        context.active_rule_ids = Some(HashSet::from(["technical-404-page".into()]));
        let mut rows = Vec::new();
        technical(&context, &mut rows);
        let probe = get(&rows, "technical-404-page");
        assert_eq!(probe["status"], "not-measured");
        assert_eq!(probe["reason"], "could-not-verify");
        assert!(
            probe["details"]["testUrl"]
                .as_str()
                .unwrap()
                .starts_with("https://example.test/seo-audit-test-nonexistent-page-")
        );
        assert!(!probe["details"]["error"].as_str().unwrap().is_empty());
    }

    fn get(o: &[Value], id: &str) -> Value {
        o.iter().find(|v| v["ruleId"] == id).unwrap().clone()
    }

    #[test]
    fn sitemap_date_drift_compares_authored_calendar_days() {
        let url = "https://example.test/guide";
        let date = "2025-12-31T23:10:00-05:00";
        let mut context = Context::from_html(
            url,
            &format!(r#"<script type="application/ld+json">{{"dateModified":"{date}"}}</script>"#),
        );
        context.sitemap_content = Some(std::sync::Arc::from("<urlset/>"));
        context.sitemap_entries = std::sync::Arc::new(vec![json!({"loc":url,"lastmod":date})]);
        let rows = run_filtered(&context, &["crawl".into()]);
        let result = get(&rows, "crawl-sitemap-date-drift");
        assert_eq!(result["status"], "pass");
        assert_eq!(result["details"]["lastmod"], "2025-12-31");
        assert_eq!(result["details"]["modified"], "2025-12-31");
    }

    #[test]
    fn presence_and_lengths() {
        let c = Context::from_html(
            "https://example.com/page",
            "<html><head><title>Short</title><meta name=description content='Hello'><link rel=canonical href='https://example.com/page'></head><body><h1>Hello</h1></body></html>",
        );
        let mut o = vec![];
        core(&c, &mut o);
        assert_eq!(get(&o, "core-title-present")["status"], "pass");
        assert_eq!(get(&o, "core-title-length")["status"], "warn");
        assert_eq!(get(&o, "core-title-length")["details"]["length"], 5);
        assert_eq!(get(&o, "core-title-unique")["reason"], "needs-crawl");
        assert_eq!(get(&o, "core-canonical-valid")["status"], "pass");
    }
    #[test]
    fn canonical_conflicts_and_attributes() {
        let mut c = Context::from_html(
            "https://example.com/page",
            "<head><link rel=canonical href='https://example.com/page' type='text/html'><link rel=canonical href='https://example.com/other'></head>",
        );
        c.headers.insert(
            "link".into(),
            "<https://example.com/different>; rel=\"canonical\"".into(),
        );
        let mut o = vec![];
        core(&c, &mut o);
        for id in [
            "core-canonical-conflicting",
            "core-canonical-attributes",
            "core-canonical-multiple",
        ] {
            assert_eq!(get(&o, id)["status"], "fail", "{id}");
        }
    }
    #[test]
    fn canonical_uses_html_base_only_for_the_html_declaration() {
        for (base, expected) in [
            ("<base href='/manual/'><base href='/catalog/'>", false),
            (
                "<base href='javascript:void(0)'><base href='/manual/'>",
                true,
            ),
            ("", true),
        ] {
            let mut c = Context::from_html(
                "https://example.com/start",
                &format!("<head>{base}<link rel=canonical href=record></head>"),
            );
            c.redirect_chain = vec![json!({"url":"https://example.com/catalog/source"})];
            c.headers
                .insert("link".into(), "<record>; rel=canonical".into());

            let mut rules = vec![];
            core(&c, &mut rules);
            let header = get(&rules, "core-canonical-header");
            let conflicting = get(&rules, "core-canonical-conflicting");
            assert_eq!(header["details"]["match"], expected, "{base}");
            assert_eq!(header["status"], if expected { "pass" } else { "warn" });
            assert_eq!(
                conflicting["status"],
                if expected { "pass" } else { "fail" }
            );
            if !expected {
                assert!(
                    header["message"]
                        .as_str()
                        .unwrap()
                        .contains("/manual/record")
                );
                assert!(
                    header["message"]
                        .as_str()
                        .unwrap()
                        .contains("/catalog/record")
                );
            }
        }
    }

    #[test]
    fn canonical_link_header_recognizes_relation_lists_and_parameters() {
        for (value, expected) in [
            (r#"</wrong>; rel="canonical index""#, Some("/wrong")),
            (
                r#"</asset,a>; rel=preload, </wrong>; title="a \"quoted\"; title, rel=preload"; ReL = "index CANONICAL""#,
                Some("/wrong"),
            ),
            (
                r#"</matching>; title="title"; rel=canonical"#,
                Some("/matching"),
            ),
            (r#"</wrong>; rel="canonicalized index""#, None),
            (
                r#"</wrong>; title="; rel=canonical, </fake>"; rel=preload"#,
                None,
            ),
            (r#"</wrong>; rel=alternate; rel=canonical"#, None),
        ] {
            let mut c = Context::from_html(
                "https://example.com/source",
                "<head><link rel=canonical href='/matching'></head>",
            );
            c.headers.insert("link".into(), value.into());

            let mut rules = vec![];
            core(&c, &mut rules);
            let header = get(&rules, "core-canonical-header");
            let conflicting = get(&rules, "core-canonical-conflicting");
            assert_eq!(
                header["details"]["headerCanonical"],
                json!(expected),
                "{value}"
            );
            let disagrees = expected == Some("/wrong");
            assert_eq!(header["status"], if disagrees { "warn" } else { "pass" });
            assert_eq!(
                conflicting["status"],
                if disagrees { "fail" } else { "pass" }
            );
        }
    }

    #[test]
    fn title_length_counts_graphemes() {
        let title = "🦀".repeat(20);
        let c = Context::from_html("https://example.com/", &format!("<title>{title}</title>"));
        let mut o = vec![];
        core(&c, &mut o);
        assert_eq!(get(&o, "core-title-length")["details"]["length"], 20);
        assert_eq!(get(&o, "core-title-length")["status"], "warn");
    }

    #[test]
    fn unicode_text_equivalence_does_not_change_url_identity() {
        let composed = Url::parse("https://例.example/café").unwrap();
        let decomposed = Url::parse("https://例.example/café").unwrap();
        assert_eq!(composed.host_str(), decomposed.host_str());
        assert!(!same_page(&composed, &decomposed));
        assert_eq!(
            crate::context::fold_text("café"),
            crate::context::fold_text("café")
        );
    }
    #[test]
    fn robots_preserves_conflicting_sources_and_agent_scopes() {
        let mut c = Context::from_html(
            "https://example.com/",
            "<meta name=robots content=index><meta name=robots content=noindex><meta name=googlebot content=follow>",
        );
        c.headers.insert(
            "x-robots-tag".into(),
            "bingbot: follow\ngooglebot: nofollow".into(),
        );
        let mut rows = vec![];
        robots(&c, &mut rows);
        let details = &get(&rows, "core-robots-directive-mismatch")["details"];
        assert_eq!(details["sources"].as_array().unwrap().len(), 5);
        assert_eq!(details["sources"][1]["value"], "noindex");
        assert_eq!(details["sources"][4]["source"], "X-Robots-Tag");
        assert_eq!(
            details["mismatches"],
            json!(["noindex", "googlebot: nofollow"])
        );
    }

    #[test]
    fn robots_conflict_and_bot_scope() {
        let mut c = Context::from_html(
            "https://example.com/",
            "<meta name=robots content='noindex,follow'>",
        );
        c.headers
            .insert("x-robots-tag".into(), "index,nofollow".into());
        let mut o = vec![];
        robots(&c, &mut o);
        assert_eq!(get(&o, "core-robots-directive-mismatch")["status"], "fail");
        assert_eq!(get(&o, "core-robots-meta")["status"], "warn");
    }
    #[test]
    fn persian_slug_uses_the_same_word_boundaries_for_eligibility_and_evidence() {
        let c = Context::from_html("https://example.com/fa/برای_یک_کتاب", "<html lang=fa>");
        let mut rows = vec![];
        url_rules(&c, &mut rows);
        let result = get(&rows, "url-stop-words");
        assert_eq!(result["status"], "warn");
        assert_eq!(result["details"]["words"], json!(["برای", "یک", "کتاب"]));
    }

    #[test]
    fn url_malformed_query_and_session() {
        let c = Context::from_html("https://example.com/a//a_A?sid=abc&x=1&x=2", "");
        let mut o = vec![];
        url_rules(&c, &mut o);
        for id in ["url-double-slash", "url-session-ids"] {
            assert_eq!(get(&o, id)["status"], "fail");
        }
        for id in ["url-parameters", "url-uppercase", "url-underscores"] {
            assert_eq!(get(&o, id)["status"], "warn");
        }
    }
    #[test]
    fn soft404_requires_error_page_evidence() {
        let c = Context::from_html(
            "https://example.com/",
            "<title>404 | Brand</title><h1>Not found</h1><p>This page does not exist.</p>",
        );
        let mut o = vec![];
        soft404(&c, &mut o);
        assert_eq!(get(&o, "technical-soft-404")["status"], "fail");
        let c = Context::from_html(
            "https://example.com/",
            "<title>Page not found</title><main><div>Store / Products</div><h1>Page not found</h1><p>The requested page could not be found.</p></main>",
        );
        let mut o = vec![];
        soft404(&c, &mut o);
        let result = get(&o, "technical-soft-404");
        assert_eq!(result["status"], "fail");
        assert_eq!(
            result["details"]["indicators"][2],
            "primary text says \"the requested page could not be found\""
        );
        let article = format!(
            "<html lang=en><title>How to fix 404 errors</title><p>{}</p>",
            "word ".repeat(300)
        );
        let c = Context::from_html("https://example.com/", &article);
        let mut o = vec![];
        soft404(&c, &mut o);
        assert_eq!(get(&o, "technical-soft-404")["status"], "pass");
    }
    #[test]
    fn soft404_accepts_short_primary_content_and_ignores_boilerplate() {
        for html in [
            "<title>Contact</title><main><h1>Contact</h1><a href='mailto:support@example.com'>Email</a></main>",
            "<title>FAQ</title><main><h1>FAQ</h1><p>What if my receipt does not exist? Ask our team.</p></main>",
            "<title>Gallery</title><main><img src='/landscape.jpg' alt='Mountain trail'></main>",
            "<title>Pricing</title><main><p>Starter is free.</p></main>",
            "<title>Legal</title><main><p>A contract does not exist until both parties sign it.</p></main>",
            "<title>Orders</title><header><h1>Not found</h1></header><nav>Page not found</nav><main><h1>Orders</h1><p>Track deliveries.</p><div hidden>The requested page could not be found.</div></main><footer>This page does not exist.</footer>",
            "<title>Guide</title><main><h1>Examples</h1><pre>This page does not exist.</pre></main>",
        ] {
            let c = Context::from_html("https://example.com/", &format!("<html lang=en>{html}"));
            let mut out = vec![];
            soft404(&c, &mut out);
            let result = get(&out, "technical-soft-404");
            assert_eq!(result["status"], "pass", "{html}: {result}");
            assert_eq!(result["details"]["contentSource"], "response");
        }
    }

    #[test]
    fn soft404_distinguishes_uncertain_rendered_and_actual_errors() {
        let html = "<title>Catalog</title><main><header><h1><span>Page</span> <span>not found</span></h1></header><p>The requested page could not be found.</p></main>";
        let mut c = Context::from_html(
            "https://example.com/",
            "<title>Catalog</title><main></main>",
        );
        let assess = |c: &Context| {
            let mut out = vec![];
            soft404(c, &mut out);
            out.pop().unwrap()
        };
        assert_eq!(assess(&c)["status"], "not-measured");
        c.rendered_html = Some(html.to_owned());
        let result = assess(&c);
        assert_eq!(result["status"], "fail", "{result}");
        assert_eq!(result["details"]["contentSource"], "rendered");
        assert_eq!(result["details"]["h1"], "Page not found");
        c.render_diagnostics =
            Some(json!({"documentUrl":"https://example.com/another","documentStatus":200}));
        assert_eq!(assess(&c)["reason"], "could-not-verify");
        c.rendered_html = None;
        c.render_diagnostics = Some(json!({"renderError":"navigation failed"}));
        assert_eq!(assess(&c)["status"], "not-measured");
        c.render_diagnostics = None;
        c.expects_rendered_document = true;
        assert_eq!(assess(&c)["details"]["contentSource"], "rendered");
        for status in [404, 410] {
            c.status = status;
            let result = assess(&c);
            assert_eq!(result["status"], "pass");
            assert_eq!(result["details"]["statusCode"], status);
        }

        let c = Context::from_html(
            "https://example.com/",
            "<main><h1>Page not found</h1></main>",
        );
        let result = assess(&c);
        assert_eq!(result["status"], "not-measured");
        assert_eq!(result["details"]["indicators"].as_array().unwrap().len(), 1);

        let c = Context::from_html(
            "https://example.com/",
            "<title>404 Not Found | HTTP status guide</title><main><h1>404 Not Found</h1><p>Use this status to report a missing resource.</p><blockquote>The requested page could not be found.</blockquote></main>",
        );
        assert_eq!(assess(&c)["status"], "not-measured");
    }
    #[test]
    fn multilingual_missing_pages_require_the_same_corroboration() {
        let cases = [
            (
                "en",
                "Page not found",
                "The requested page could not be found.",
            ),
            ("fa", "صفحه یافت نشد", "صفحه مورد نظر یافت نشد."),
            ("ar", "الصفحة غير موجودة", "الصفحة المطلوبة غير موجودة."),
            ("he", "הדף לא נמצא", "הדף המבוקש לא נמצא."),
            (
                "de",
                "Seite nicht gefunden",
                "Die angeforderte Seite wurde nicht gefunden.",
            ),
            (
                "fr",
                "Page introuvable",
                "La page demandée est introuvable.",
            ),
            (
                "es",
                "Página no encontrada",
                "No se ha encontrado la página solicitada.",
            ),
            (
                "pt",
                "Página não encontrada",
                "A página solicitada não foi encontrada.",
            ),
            (
                "ru",
                "Страница не найдена",
                "Запрошенная страница не найдена.",
            ),
            ("tr", "Sayfa bulunamadı", "Aradığınız sayfa bulunamadı."),
            ("zh-Hans", "页面未找到", "您请求的页面不存在。"),
            (
                "ja",
                "ページが見つかりません",
                "お探しのページが見つかりません。",
            ),
        ];
        for (lang, heading, body) in cases {
            let html = format!(
                "<html lang='{lang}'><title>404 | Store</title><main><h1>{heading}</h1><p>{body}</p></main>"
            );
            let mut context = Context::from_html("https://example.com/", &html);
            let mut out = vec![];
            soft404(&context, &mut out);
            assert_eq!(out[0]["status"], "fail", "{lang}: {}", out[0]);

            context.rendered_html = Some(format!(
                "<html lang='{lang}'><title>Catalogue</title><main><p>✓</p></main><footer>{heading}</footer>"
            ));
            out.clear();
            soft404(&context, &mut out);
            assert_eq!(out[0]["status"], "pass", "{lang}: {}", out[0]);
            assert_eq!(out[0]["details"]["contentSource"], "rendered");
        }
    }

    #[test]
    fn unsupported_language_is_not_evidence_of_a_healthy_200() {
        for (lang, label) in [
            ("lang=hi", "संपर्क"),
            ("lang=bn", "যোগাযোগ"),
            ("lang=ko", "연락처"),
            ("lang=th", "ติดต่อเรา"),
            ("", "Contact"),
            ("lang=en_US", "Contact"),
            ("lang=en", "<span lang=th>ติดต่อเรา</span>"),
        ] {
            let context = Context::from_html(
                "https://example.com/",
                &format!("<html {lang}><title>Catalogue</title><main><p>{label}</p></main>"),
            );
            let mut out = vec![];
            soft404(&context, &mut out);
            assert_eq!(out[0]["status"], "not-measured", "{lang}: {}", out[0]);
            assert_eq!(out[0]["reason"], "could-not-verify");
        }
    }

    #[test]
    fn canonical_chain_loop_and_unfetched() {
        let mut c = Context::from_html("https://example.com/a", "<link rel=canonical href='/b'>");
        c.site_pages = vec![
            json!({"url":"https://example.com/a","html":"<link rel=canonical href='/b'>"}),
            json!({"url":"https://example.com/b","html":"<link rel=canonical href='/a'>"}),
        ]
        .into();
        let mut o = vec![];
        crawl_cross(&c, &crawl_links(&c), &mut o);
        assert_eq!(get(&o, "crawl-canonical-loop")["status"], "fail");
        assert_eq!(get(&o, "crawl-canonical-chain")["status"], "pass");
        std::sync::Arc::make_mut(&mut c.site_pages).pop();
        let mut o = vec![];
        crawl_cross(&c, &crawl_links(&c), &mut o);
        assert_eq!(get(&o, "crawl-canonical-loop")["status"], "not-measured");
    }
    #[test]
    fn redirect_loops_and_refresh() {
        let mut c = Context::from_html(
            "https://example.com/a",
            "<meta http-equiv=refresh content='0;url=/b'>",
        );
        c.redirect_chain = vec![
            json!({"url":"https://example.com/a","statusCode":301}),
            json!({"url":"https://example.com/a","statusCode":200}),
        ];
        let mut o = vec![];
        redirects(&c, &mut o);
        assert_eq!(get(&o, "redirect-loop")["status"], "fail");
        assert_eq!(get(&o, "redirect-meta-refresh")["status"], "fail");
    }
    #[test]
    fn differential_core_url_redirect_fixtures() {
        let fixtures: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/group1-reference.json"))
                .unwrap();
        let mut differences = Vec::new();
        for case in fixtures["cases"].as_array().unwrap() {
            let mut c = Context::from_html(
                case["url"].as_str().unwrap(),
                case["html"].as_str().unwrap(),
            );
            for (k, v) in case["headers"].as_object().unwrap() {
                c.headers.insert(k.clone(), v.as_str().unwrap().into());
            }
            let mut actual = vec![];
            core(&c, &mut actual);
            url_rules(&c, &mut actual);
            redirects(&c, &mut actual);
            let captured = case["expected"].as_array().unwrap();
            let model_10 = &case["model10Expected"];
            if let Some(overrides) = model_10.as_object() {
                for (id, expected) in overrides {
                    assert_eq!(expected["ruleId"], id.as_str());
                    assert!(captured.iter().any(|row| row["ruleId"] == id.as_str()));
                }
            }
            for reference in captured {
                let id = reference["ruleId"].as_str().unwrap();
                let expected = model_10.get(id).unwrap_or(reference);
                let found = actual.iter().find(|r| r["ruleId"] == id).expect(id);
                if expected != found {
                    differences.push(format!(
                        "{} {id}\nexpected: {expected}\nactual: {found}",
                        case["name"].as_str().unwrap()
                    ));
                }
            }
        }
        assert!(
            differences.is_empty(),
            "{} differences:\n{}",
            differences.len(),
            differences.join("\n\n")
        );
    }
    #[test]
    fn unavailable_dates_preserve_rfc_commas_and_bot_scope() {
        for value in [
            "Thu, 25 Jun 2026 15:00:00 PST",
            "Thursday, 25-Jun-26 15:00:00 PST",
        ] {
            assert_eq!(
                unavailable_stamp(parse_unavailable(value).unwrap()),
                "2026-06-25T23:00:00+00:00"
            );
        }
        assert_eq!(
            unavailable_values(
                "noarchive, unavailable_after: Thu, 25 Jun 2026 15:00:00 PST, nosnippet"
            ),
            vec!["Thu, 25 Jun 2026 15:00:00 PST"]
        );
        let mut c = Context::from_html("https://example.com/", "");
        c.headers.insert(
            "x-robots-tag".into(),
            "bingbot: unavailable_after: 2020-01-01".into(),
        );
        let mut o = vec![];
        unavailable(&c, &mut o);
        assert_eq!(o[0]["status"], "not-measured");
        c.headers.insert(
            "x-robots-tag".into(),
            "googlebot: unavailable_after: 2020-01-01".into(),
        );
        let mut o = vec![];
        unavailable(&c, &mut o);
        assert_eq!(o[0]["status"], "fail");
        assert_eq!(o[0]["details"]["declared"][0]["source"], "header");
    }
    #[test]
    fn duplicate_titles_exclude_nonindexable_pages() {
        let mut c = Context::from_html("https://example.com/a", "<title>Same Title</title>");
        c.site_pages = vec![
            json!({"url":"https://example.com/a","title":"Same Title","html":"<title>Same Title</title>","statusCode":200}),
            json!({"url":"https://example.com/b","title":"same  title","html":"<meta name=robots content=noindex>","statusCode":200}),
        ].into();
        assert_eq!(title_unique(&c, "Same Title")["status"], "pass");
        std::sync::Arc::make_mut(&mut c.site_pages)[1]["html"] =
            json!("<title>same  title</title>");
        assert_eq!(title_unique(&c, "Same Title")["status"], "warn");
        std::sync::Arc::make_mut(&mut c.site_pages)[0]["html"] =
            json!("<meta name=robots content=noindex>");
        assert_eq!(title_unique(&c, "Same Title")["reason"], "not-compared");
    }
    #[test]
    fn isolation_propagates_from_canonical_only_source() {
        let mut c = Context::from_html("https://example.com/target", "");
        c.site_pages = vec![
            json!({"url":"https://example.com/","html":"","discoverySources":["entry"]}),
            json!({"url":"https://example.com/isolated","html":"<a href='/target'>Target</a>","discoverySources":["canonical"]}),
            json!({"url":"https://example.com/target","html":"","discoverySources":["link"]}),
        ].into();
        let unknown = isolated_result(&c, &crawl_links(&c));
        assert_eq!(unknown["status"], "not-measured");
        assert_eq!(unknown["reason"], "could-not-verify");

        let target = &mut Arc::make_mut(&mut c.site_pages)[2];
        target["statusCode"] = json!(200);
        target["html"] = json!("<title>Target</title><p>Observed target content</p>");
        c.crawl_links = Some(Arc::new(CrawlLinksCache::new(&c.site_pages)));
        let cached = crawl_links(&c);
        assert!(Arc::ptr_eq(&cached, &crawl_links(&c)));
        let r = isolated_result(&c, &cached);
        assert_eq!(r["status"], "fail");
        assert_eq!(r["details"]["isolationKind"], "isolated-linkers-only");
        std::sync::Arc::make_mut(&mut c.site_pages)[0]["html"] =
            json!("<a href='/target'>Target</a>");
        assert_eq!(isolated_result(&c, &crawl_links(&c))["status"], "pass");
    }

    #[test]
    fn a_followed_rendered_link_establishes_crawl_reachability() {
        let mut c = Context::from_html("https://example.com/target", "");
        c.site_pages = vec![
            json!({"url":"https://example.com/","html":"<title>Client-rendered entry</title>",
                "crawlLinks":[{"href":"https://example.com/target","isNoFollow":false}],
                "discoverySources":["entry"]}),
            json!({"url":"https://example.com/target","html":"<title>Target</title>",
                "discoverySources":["javascript","sitemap"]}),
        ]
        .into();
        let graph = crawl_links(&c);
        assert_eq!(graph.inbound(c.url.as_str()), ["https://example.com/"]);
        assert_eq!(isolated_result(&c, &graph)["status"], "pass");
    }

    #[test]
    fn crawl_link_graph_is_shared_and_preserves_inbound_evidence() {
        let inventory = Arc::new(vec![
            json!({"url":"https://example.com/","html":"<a href='/p'>Page</a><a href='/%70#section'>Also page</a>","discoverySources":["entry"]}),
            json!({"url":"https://example.com/hidden","html":"<meta name=robots content=nofollow><a href='/p'>Page</a>"}),
            json!({"url":"https://example.com/error","html":"<a href='/p'>Page</a>","statusCode":404}),
            json!({"url":"https://example.com/a","html":"<a href='/p' rel='nofollow noreferrer'>Ignored</a><a href='/%70'>Page</a>"}),
            json!({"url":"https://example.com/p","html":"<a href='/p#section'>Self</a>","discoverySources":["link"]}),
        ]);
        let cache = Arc::new(CrawlLinksCache::new(&inventory));
        let mut entry = Context::from_html("https://example.com/", "");
        let mut page = Context::from_html("https://example.com/p", "");
        for context in [&mut entry, &mut page] {
            context.site_pages = Arc::clone(&inventory);
            context.crawl_links = Some(Arc::clone(&cache));
        }
        let links = crawl_links(&entry);
        assert!(Arc::ptr_eq(&links, &crawl_links(&page)));
        assert_eq!(
            links.inbound("https://example.com/%70#other"),
            ["https://example.com/", "https://example.com/a"]
        );
        let result = isolated_result(&page, &links);
        assert_eq!(result["status"], "pass");
        assert_eq!(result["details"]["inboundLinkerCount"], 2);
    }

    #[test]
    fn crawl_link_graph_propagates_isolation_in_any_inventory_order() {
        let graph = CrawlLinks::from_inventory(&[
            json!({"url":"https://example.com/","html":"<title>Entry</title>","discoverySources":["entry"]}),
            json!({"url":"https://example.com/last","html":"<title>Last</title>","discoverySources":["link"]}),
            json!({"url":"https://example.com/middle","html":"<a href='/last'>Last</a>","discoverySources":["link"]}),
            json!({"url":"https://example.com/first","html":"<a href='/middle'>Middle</a>","discoverySources":["sitemap"]}),
        ]);
        assert_eq!(
            graph.isolated(),
            ["first", "middle", "last"]
                .map(|path| format!("https://example.com/{path}"))
                .into()
        );
    }
}
