//! Keep one bounded sample of pairs until every observed page has had a chance to fill it.
use super::*;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Pairs(Vec<([Url; 2], [Option<Value>; 2])>);

fn html_type(media: Option<&str>) -> bool {
    media.is_some_and(|s| {
        matches!(
            s.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "text/html" | "application/xhtml+xml"
        )
    })
}

// Retain the query for comparison only. Two destinations that differ by
// query must not become equal just because their evidence is redacted.
fn destination(base: &Url, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') || href.len() > 2048 {
        return None;
    }
    let mut url = crate::context::validate_url(base.join(href).ok()?.as_str()).ok()?;
    url.set_fragment(None);
    Some(url.into())
}

fn display(mut row: Value) -> Value {
    for key in ["url", "redirect", "canonical"] {
        if let Some(value) = row[key].as_str()
            && let Ok(url) = Url::parse(value)
        {
            row[key] = json!(evidence_url(&url));
            if url.query().is_some() {
                row[format!("{key}QueryRedacted")] = json!(true);
            }
        }
    }
    row
}

fn summary(
    url: &Url,
    status: u16,
    location: Option<&str>,
    doc: Option<&scraper::Html>,
    source: &str,
    mitigation: Option<&str>,
) -> Value {
    let redirect = location.and_then(|s| destination(url, s));
    let mut row = json!({"url":url.as_str(),"status":status,"redirect":redirect,"source":source});
    if mitigation.is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
        || challenge_markup(status, doc)
    {
        row["reason"] = json!("challenge-signal");
        return row;
    }
    if let Some(doc) = doc.filter(|_| status == 200) {
        let selector = scraper::Selector::parse("head link[rel~=canonical i][href]").unwrap();
        let base = crate::context::discovery_base(doc, url);
        let mut canonicals = doc.select(&selector);
        if let Some(el) = canonicals.next()
            && canonicals.next().is_none()
        {
            row["canonical"] = json!(el.attr("href").and_then(|href| destination(&base, href)));
        }
        let text = Context::main_text_from_document(doc);
        if !text.is_empty() {
            row["primaryTextSha256"] = json!(hex::encode(Sha256::digest(text.as_bytes())));
            row["textLength"] = json!(text.chars().count());
        }
    }
    row
}

fn verdict(a: &Value, b: &Value) -> &'static str {
    if a["reason"] == "challenge-signal" || b["reason"] == "challenge-signal" {
        return "unverified";
    }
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
    } else if a["textLength"].as_u64().unwrap_or_default() >= 80 {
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
        let doc = (!page.headers.contains_key("content-range")
            && html_type(page.headers.get("content-type").map(String::as_str)))
        .then_some(&page.document);
        let final_url = page.document_url();
        let other = usize::from(!url.path().ends_with('/'));
        let (urls, rows) = &mut self.0[index];
        if final_url.as_ref() == &urls[other] && rows[other].is_none() {
            rows[other] = Some(summary(
                &final_url,
                page.status,
                None,
                doc,
                "crawl-redirect-target",
                page.header("cf-mitigated"),
            ));
        }
        let hop = page.redirect_chain.first();
        rows[usize::from(url.path().ends_with('/'))] = Some(summary(
            url,
            hop.and_then(|h| h["statusCode"].as_u64())
                .unwrap_or(page.status as u64) as u16,
            hop.and_then(|h| h["location"].as_str()),
            doc,
            "crawl",
            page.header("cf-mitigated"),
        ));
    }

    pub(crate) fn finish(
        self,
        entry: &Context,
        filter: &UrlFilter,
        agent: &str,
        skip_reason: Option<&str>,
    ) -> Vec<Value> {
        let mut blocked = skip_reason;
        let policy = robots(entry).map(|body| RobotsMatcher::new(body, agent));
        let end = Instant::now() + Duration::from_secs(12);
        let end = entry.fetcher.crawl_deadline.map_or(end, |d| end.min(d));
        let fetcher = entry.fetcher.diagnostic_client(&entry.document_url());
        self.0
            .into_iter()
            .map(|(urls, rows)| {
                let [a, b] = std::array::from_fn(|i| {
                    let url = &urls[i];
                    if let Some(row) = &rows[i] {
                        return row.clone();
                    }
                    let unavailable = |reason: &str| json!({"url":url.as_str(),"reason":reason});
                    if let Some(reason) = blocked {
                        return unavailable(reason);
                    }
                    if Instant::now() >= end || fetcher.cancelled() {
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
                            headers: crate::context::page_headers(),
                            max_bytes: MAX_BODY_BYTES,
                            timeout_ms: Some(3000),
                            abandon_deadline: Some(end),
                            ..Default::default()
                        },
                    ) else {
                        return unavailable("request-failed");
                    };
                    if response.status == 429 || response.header("retry-after").is_some() {
                        blocked = Some("host-rate-limited");
                    }
                    let lease = entry.admit_probe(&response).ok();
                    let doc = (read
                        && lease.is_some()
                        && response.header("content-range").is_none()
                        && html_type(response.header("content-type")))
                    .then(|| scraper::Html::parse_document(&response.html));
                    summary(
                        url,
                        response.status,
                        response.header("location"),
                        doc.as_ref(),
                        "probe",
                        response.header("cf-mitigated"),
                    )
                });
                json!({"state":verdict(&a,&b),"withoutSlash":display(a),"withSlash":display(b)})
            })
            .collect()
    }
}

#[test]
fn observed_redirect_fills_both_slots_without_a_probe() {
    let mut page = Context::from_html("https://example.test/faq", "<main>FAQ</main>");
    page.redirect_chain = vec![
        json!({"url":page.url.as_str(),"statusCode":301,"location":"/faq/"}),
        json!({"url":"https://example.test/faq/","statusCode":200}),
    ];
    let mut pairs = Pairs::default();
    pairs.observe(&page);
    let result = pairs.finish(
        &page,
        &UrlFilter::new(Default::default()).unwrap(),
        "Sonjoo",
        Some("probe-unavailable"),
    );
    assert_eq!(result[0]["state"], "redirect-consolidation");
    assert_eq!(result[0]["withSlash"]["source"], "crawl-redirect-target");
}

#[test]
fn classification_requires_corroboration() {
    let doc = scraper::Html::parse_document(
        "<main>This is a sufficiently long article about test fixtures with a substantial amount of unique text.</main>",
    );
    let url = Url::parse("https://example.test/faq").unwrap();
    let a = summary(&url, 200, None, Some(&doc), "crawl", None);
    let other = url.join("/faq/").unwrap();
    let row = |code, location, html| summary(&other, code, location, html, "probe", None);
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

#[test]
fn canonical_evidence_is_validated_and_redacted_after_comparison() {
    let url = Url::parse("https://example.test/faq").unwrap();
    let page = |href: &str| {
        let doc = scraper::Html::parse_document(&format!("<link rel=canonical href='{href}'>"));
        summary(&url, 200, None, Some(&doc), "crawl", None)
    };
    for bad in [
        "javascript:void(0)",
        "https://user:pw@example.test/a",
        "#",
        "",
    ] {
        let a = page(bad);
        assert_eq!(verdict(&a, &a), "unverified");
    }
    let a = page("/catalog?key=private");
    let b = page("/catalog?key=other");
    assert_eq!(verdict(&a, &a), "shared-canonical");
    assert_eq!(verdict(&a, &b), "unverified");
    assert_eq!(display(a)["canonical"], "https://example.test/catalog");
    let redirect = summary(&url, 301, Some("/faq/?key=private"), None, "crawl", None);
    assert!(!display(redirect).to_string().contains("private"));
}

#[test]
fn ranged_html_cannot_confirm_a_duplicate() {
    let mut page = Context::from_html(
        "https://example.test/faq",
        "<main>This article is long enough to make two identical excerpts look like duplicate pages.</main>",
    );
    page.headers
        .insert("content-type".into(), "text/html".into());
    page.headers
        .insert("content-range".into(), "bytes 0-98/207".into());
    let mut pairs = Pairs::default();
    pairs.observe(&page);
    assert!(pairs.0[0].1[0].as_ref().unwrap()["primaryTextSha256"].is_null());
}
