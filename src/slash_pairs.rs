//! Keep one bounded sample of pairs until every observed page has had a chance to fill it.
use super::*;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Pairs(Vec<([Url; 2], [Option<Value>; 2])>);

fn summary(
    url: &Url,
    status: u16,
    location: Option<&str>,
    doc: Option<&scraper::Html>,
    source: &str,
) -> Value {
    let redirect = location
        .and_then(|s| url.join(s).ok())
        .map(|u| u.to_string());
    let mut row = json!({"url":url.as_str(),"status":status,"redirect":redirect,"source":source});
    if let Some(doc) = doc.filter(|_| status == 200) {
        let selector = scraper::Selector::parse("head link[rel~=canonical i][href]").unwrap();
        let base = crate::context::discovery_base(doc, url);
        row["canonical"] = json!(
            doc.select(&selector)
                .next()
                .and_then(|el| base.join(el.attr("href")?).ok())
                .map(|u| u.to_string())
        );
        let text = Context::main_text_from_document(doc);
        if !text.is_empty() {
            row["primaryTextSha256"] = json!(hex::encode(Sha256::digest(text.as_bytes())));
            row["textLength"] = json!(text.chars().count());
        }
    }
    row
}

fn verdict(a: &Value, b: &Value) -> &'static str {
    if [(a, b), (b, a)].into_iter().any(|(x, y)| {
        matches!(x["status"].as_u64(), Some(301 | 302 | 303 | 307 | 308))
            && x["redirect"] == y["url"]
            && y["status"] == 200
    }) {
        return "redirect-consolidation";
    }
    if a["status"] != 200 || b["status"] != 200 {
        return "unverified";
    }
    if a["canonical"].is_string() && a["canonical"] == b["canonical"] {
        return "shared-canonical";
    }
    if !a["primaryTextSha256"].is_string() || !b["primaryTextSha256"].is_string() {
        return "unverified";
    }
    if a["primaryTextSha256"] != b["primaryTextSha256"] {
        "different-content"
    } else if a["textLength"].as_u64().unwrap_or_default() >= 32 {
        "likely-duplicate"
    } else {
        "unverified"
    }
}

impl Pairs {
    pub(crate) fn observe(&mut self, page: &Context) {
        let url = &page.url;
        if url.path() == "/"
            || url.path().ends_with("//")
            || url.query().is_some()
            || url.fragment().is_some()
            || url
                .path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .is_some_and(|s| s.contains('.'))
        {
            return;
        }
        let mut plain = url.clone();
        plain.set_path(url.path().trim_end_matches('/'));
        let pos = self.0.iter().position(|(urls, _)| urls[0] == plain);
        let index = match pos {
            Some(i) => i,
            None if self.0.len() < 8 => {
                let mut slash = plain.clone();
                slash.set_path(&format!("{}/", plain.path()));
                self.0.push(([plain, slash], [None, None]));
                self.0.len() - 1
            }
            _ => return,
        };
        let hop = page.redirect_chain.first();
        self.0[index].1[usize::from(url.path().ends_with('/'))] = Some(summary(
            url,
            hop.and_then(|h| h["statusCode"].as_u64())
                .unwrap_or(page.status as u64) as u16,
            hop.and_then(|h| h["location"].as_str()),
            Some(&page.document),
            "crawl",
        ));
    }

    pub(crate) fn finish(
        self,
        entry: &Context,
        filter: &UrlFilter,
        agent: &str,
        mut allowed: bool,
    ) -> Vec<Value> {
        let policy = robots(entry).map(|body| RobotsMatcher::new(body, agent));
        let end = Instant::now() + Duration::from_secs(12);
        let end = entry.fetcher.crawl_deadline.map_or(end, |d| end.min(d));
        let fetcher = entry.fetcher.clone().with_network_mode("strict", vec![]);
        self.0
            .into_iter()
            .map(|(urls, rows)| {
                let [a, b] = std::array::from_fn(|i| {
                    let url = &urls[i];
                    if let Some(row) = &rows[i] {
                        return row.clone();
                    }
                    let unavailable = |reason: &str| json!({"url":url.as_str(),"reason":reason});
                    if !allowed || Instant::now() >= end || fetcher.cancelled() {
                        return unavailable("probe-unavailable");
                    }
                    if url.origin() != entry.document_url().origin()
                        || !filter.should_crawl(url.as_str())
                        || !fetcher.crawl_navigation_allowed(url.as_str())
                    {
                        return unavailable("outside-scope");
                    }
                    let Some(policy) = &policy else {
                        return unavailable("robots-unavailable");
                    };
                    if !policy.is_allowed(url.as_str())
                        || policy.crawl_delay_seconds.is_some_and(|d| d > 0.)
                    {
                        return unavailable("robots-restricted");
                    }
                    let Ok((response, read)) = fetcher.observe_response(
                        url.as_str(),
                        RequestOptions {
                            max_bytes: MAX_BODY_BYTES,
                            timeout_ms: Some(3000),
                            abandon_deadline: Some(end),
                            ..Default::default()
                        },
                    ) else {
                        return unavailable("request-failed");
                    };
                    if response.status == 429 || response.header("retry-after").is_some() {
                        allowed = false;
                    }
                    let lease = entry.admit_probe(&response).ok();
                    let doc = (read
                        && lease.is_some()
                        && response
                            .header("content-type")
                            .is_some_and(|s| s.starts_with("text/html")))
                    .then(|| scraper::Html::parse_document(&response.html));
                    summary(
                        url,
                        response.status,
                        response.header("location"),
                        doc.as_ref(),
                        "probe",
                    )
                });
                json!({"state":verdict(&a,&b),"withoutSlash":a,"withSlash":b})
            })
            .collect()
    }
}

#[test]
fn classification_requires_corroboration() {
    let doc = scraper::Html::parse_document(
        "<main>This is a sufficiently long article about test fixtures.</main>",
    );
    let url = Url::parse("https://example.test/faq").unwrap();
    let a = summary(&url, 200, None, Some(&doc), "crawl");
    let other = url.join("/faq/").unwrap();
    let row = |code, location, html| summary(&other, code, location, html, "probe");
    assert_eq!(verdict(&a, &row(200, None, Some(&doc))), "likely-duplicate");
    assert_eq!(
        verdict(&a, &row(301, Some("/faq"), None)),
        "redirect-consolidation"
    );
    assert_eq!(verdict(&a, &row(200, None, None)), "unverified");
    assert_eq!(
        verdict(&a, &json!({"reason":"robots-restricted"})),
        "unverified"
    );
    let different = scraper::Html::parse_document("<main>Different</main>");
    assert_eq!(
        verdict(&a, &row(200, None, Some(&different))),
        "different-content"
    );
}
