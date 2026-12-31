//! Path glob filtering and query normalization, ported from the pinned URL filter.
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Url;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UrlFilterOptions {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exclude_link_selectors: Vec<String>,
    pub allow_query_params: Vec<String>,
    pub drop_query_prefixes: Vec<String>,
}
impl Default for UrlFilterOptions {
    fn default() -> Self {
        Self {
            include: vec![],
            exclude: vec![],
            exclude_link_selectors: vec![],
            allow_query_params: vec![],
            drop_query_prefixes: ["utm_", "gclid", "fbclid", "mc_", "_ga"]
                .map(str::to_owned)
                .into(),
        }
    }
}
impl UrlFilterOptions {
    pub(crate) fn link_rules(&self) -> Result<Vec<scraper::Selector>> {
        anyhow::ensure!(
            self.exclude_link_selectors.len() <= 32,
            "At most 32 link selectors are supported"
        );
        self.exclude_link_selectors
            .iter()
            .map(|rule| {
                anyhow::ensure!(rule.len() <= 512, "Link selector exceeds 512 bytes");
                scraper::Selector::parse(rule)
                    .map_err(|_| anyhow::anyhow!("Invalid link exclusion CSS selector: {rule}"))
            })
            .collect()
    }

    pub(crate) fn from_crawler_config(config: &serde_json::Value) -> Self {
        let array = |key: &str| {
            config[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        Self {
            include: array("include"),
            exclude: array("exclude"),
            exclude_link_selectors: array("exclude_link_selectors"),
            allow_query_params: array("allow_query_params"),
            drop_query_prefixes: array("drop_query_prefixes"),
        }
    }
}
#[derive(Clone, Debug)]
pub struct UrlFilter {
    options: UrlFilterOptions,
    include: Vec<Regex>,
    exclude: Vec<Regex>,
    selectors: Vec<scraper::Selector>,
}
pub fn glob_to_regex(pattern: &str) -> Result<Regex> {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                out.push_str(".*");
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push('.'),
            c => out.push_str(&regex::escape(&c.to_string())),
        }
    }
    if pattern.ends_with("/**") {
        out.truncate(out.len() - 3);
        out.push_str("(/.*)?");
    }
    Ok(Regex::new(&format!("^{out}$"))?)
}
fn pathname(input: &str) -> String {
    Url::parse(input)
        .map(|u| u.path().into())
        .unwrap_or_else(|_| {
            if input.starts_with('/') {
                input.into()
            } else {
                format!("/{input}")
            }
        })
}
impl UrlFilter {
    pub(crate) fn excluded_by(&self, link: scraper::ElementRef<'_>) -> Option<&str> {
        self.selectors
            .iter()
            .position(|selector| {
                selector.matches(&link)
                    || link
                        .ancestors()
                        .filter_map(scraper::ElementRef::wrap)
                        .any(|el| selector.matches(&el))
            })
            .map(|index| self.options.exclude_link_selectors[index].as_str())
    }
    pub(crate) fn has_link_rules(&self) -> bool {
        !self.selectors.is_empty()
    }

    pub fn new(options: UrlFilterOptions) -> Result<Self> {
        let include = options
            .include
            .iter()
            .map(|s| glob_to_regex(s))
            .collect::<Result<Vec<_>>>()?;
        let exclude = options
            .exclude
            .iter()
            .map(|s| glob_to_regex(s))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            selectors: options.link_rules()?,
            options,
            include,
            exclude,
        })
    }
    pub fn should_crawl(&self, input: &str) -> bool {
        if self.include.is_empty() && self.exclude.is_empty() {
            return true;
        }
        let path = pathname(input);
        (self.include.is_empty() || self.include.iter().any(|r| r.is_match(&path)))
            && !self.exclude.iter().any(|r| r.is_match(&path))
    }
    pub fn matches_pattern(input: &str, pattern: &str) -> Result<bool> {
        Ok(glob_to_regex(pattern)?.is_match(&pathname(input)))
    }
    pub(crate) fn options(&self) -> &UrlFilterOptions {
        &self.options
    }
    pub fn normalize_url(&self, input: &str) -> String {
        Self::normalize_with_options(input, &self.options)
    }
    pub fn normalize_with_options(input: &str, options: &UrlFilterOptions) -> String {
        let Ok(mut url) = Url::parse(input) else {
            return input.into();
        };
        url.set_fragment(None);
        let allow: HashSet<_> = options
            .allow_query_params
            .iter()
            .map(String::as_str)
            .collect();
        let mut params = url
            .query_pairs()
            .filter(|(key, _)| {
                if allow.is_empty() {
                    !options
                        .drop_query_prefixes
                        .iter()
                        .any(|prefix| key.to_lowercase().starts_with(&prefix.to_lowercase()))
                } else {
                    allow.contains(key.as_ref())
                }
            })
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect::<Vec<_>>();
        params.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
        if params.is_empty() {
            url.set_query(None);
        } else {
            url.query_pairs_mut().clear().extend_pairs(params);
        }
        url.to_string()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glob_boundaries_and_include_exclude() {
        let f = UrlFilter::new(UrlFilterOptions {
            include: vec!["/blog/**".into()],
            exclude: vec!["/blog/private/**".into()],
            ..Default::default()
        })
        .unwrap();
        for p in ["/blog", "/blog/", "/blog/article", "/blog/2026/a"] {
            assert!(f.should_crawl(p), "{p}")
        }
        assert!(!f.should_crawl("/blog/private"));
        assert!(!f.should_crawl("/blogs"));
        assert!(!UrlFilter::matches_pattern("/a/b/c", "/a/*").unwrap());
        assert!(UrlFilter::matches_pattern("/a/x", "/a/?").unwrap());
    }
    #[test]
    fn normalized_queries_match_url_search_params() {
        let f = UrlFilter::new(Default::default()).unwrap();
        assert_eq!(
            f.normalize_url("https://example.com/a/?z=1&utm_source=x&a=hello%20world#top"),
            "https://example.com/a/?a=hello+world&z=1"
        );
        assert_eq!(
            f.normalize_url("https://example.com/a/"),
            "https://example.com/a/"
        );
    }
}
