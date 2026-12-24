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

mod core_checks;
mod crawl_checks;
mod redirect_checks;
mod technical_checks;
mod url_checks;

use core_checks::core;
pub(crate) use core_checks::observed_robots_arguments;
pub(crate) use crawl_checks::{CrawlLinksCache, orphan_url_ineligibility, sitemap_contains_page};
use crawl_checks::{
    crawl, date_parse, original_response_status, page_can, page_doc, page_is_observed,
};
pub(crate) use redirect_checks::redirect_loop_result;
use redirect_checks::redirects;
use technical_checks::technical;
pub(super) use url_checks::percent_decode;
use url_checks::{uppercase_path_letters, url_rules};
#[cfg(test)]
mod tests;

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
pub(crate) fn split_link_header(value: &str, delimiter: char) -> impl Iterator<Item = &str> {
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

pub(crate) fn link_target_for_relation<'a>(link: &'a str, expected: &str) -> Option<&'a str> {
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

pub(crate) fn header_canonicals(c: &Context) -> impl Iterator<Item = &str> {
    c.header("link")
        .into_iter()
        .flat_map(|header| split_link_header(header, ','))
        .filter_map(|link| link_target_for_relation(link, "canonical"))
}

fn header_canonical(c: &Context) -> Option<&str> {
    header_canonicals(c).next()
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
