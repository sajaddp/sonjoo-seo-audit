use super::RobotsMatcher;
use crate::{
    context::{Context, Fetcher, RequestOptions},
    rules::group2::{constants, near_duplicates},
    url_filter::UrlFilter,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::Instant;
use url::Url;

const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SEARCH_CRAWLERS: [(&str, &str); 3] = [
    (
        "Googlebot",
        "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
    ),
    (
        "bingbot",
        "Mozilla/5.0 (compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm)",
    ),
    (
        "OAI-SearchBot",
        "Mozilla/5.0 (compatible; OAI-SearchBot/1.0; +https://openai.com/searchbot)",
    ),
];
pub(crate) const MAX_PAGES: usize = 2;
const MAX_ROBOTS: usize = 500 * 1024;
const MAX_BODY_BYTES: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 2;

fn robots(context: &Context) -> Option<&str> {
    match (
        context.robots_response_status,
        context.robots_txt.as_deref(),
    ) {
        (Some(404 | 410), _) => Some(""),
        (Some(200), Some(body))
            if body.len() <= MAX_ROBOTS
                && !body.contains('\u{fffd}')
                && !body
                    .trim_start_matches('\u{feff}')
                    .trim_start()
                    .starts_with('<') =>
        {
            Some(body)
        }
        _ => None,
    }
}

fn permission(matcher: &RobotsMatcher, url: &Url) -> Value {
    let rule = matcher.deciding_rule(url.as_str());
    let state = if rule.is_some_and(|rule| !rule.allow) {
        "disallowed"
    } else {
        "allowed"
    };
    json!({
        "state": state, "matchedGroup": matcher.matched_agent,
        "directive": rule.map(|rule| json!({
            "name": if rule.allow { "Allow" } else { "Disallow" },
            "value": rule.pattern.chars().take(512).collect::<String>(), "line": rule.line
        }))
    })
}

pub(crate) fn robots_report(context: &Context) -> Value {
    let url = context.document_url();
    let mut report = json!({"url":url.join("/robots.txt").ok(), "statusCode":context.robots_response_status,
        "interpretation":"RFC 9309 access rules. Providers may handle extensions differently."});
    let Some(body) = robots(context) else {
        report["state"] = json!("unavailable");
        return report;
    };
    report["state"] = json!("observed");
    let groups = RobotsMatcher::parse(body, true);
    let known = constants("geo/ai-bot-access.ts", "AI_BOTS_BY_PURPOSE");
    let mut products: Vec<_> = SEARCH_CRAWLERS
        .iter()
        .map(|(product, _)| *product)
        .chain(["citation", "training"].into_iter().flat_map(|key| {
            known[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
        }))
        .collect();
    products.sort_unstable();
    products.dedup();
    let extension_only: std::collections::HashSet<_> = RobotsMatcher::parse(body, false)
        .into_iter()
        .filter(|group| !group.has_access_directive)
        .filter_map(|group| group.delay_line)
        .collect();
    let mut notes = Vec::new();
    for (index, raw) in body.lines().enumerate() {
        if index == 1024 || notes.len() == 24 {
            report["notesLimited"] = json!(true);
            break;
        }
        let line = index + 1;
        let record = raw
            .trim_start_matches('\u{feff}')
            .split('#')
            .next()
            .unwrap_or("");
        let Some((key, value)) = record.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        let directive = || raw.chars().take(256).collect::<String>();
        match key.as_str() {
            "user-agent"
                if !value.is_empty()
                    && value.len() <= 32
                    && value != "*"
                    && !products
                        .iter()
                        .any(|product| product.eq_ignore_ascii_case(value)) =>
            {
                let lower = value.to_ascii_lowercase();
                let mut close = products.iter().copied().filter(|product| {
                    crate::config::edit_distance(&lower, &product.to_ascii_lowercase()) == 1
                });
                if let Some(suggestion) = close.next().filter(|_| close.next().is_none()) {
                    notes.push(json!({"line":line,"directive":directive(),"kind":"possible-crawler-token-typo",
                        "suggestedToken":suggestion,"interpretation":"The two crawler tokens are distinct.",
                        "recommendation":"Check the provider's documented token before changing the group."}));
                }
            }
            "crawl-delay" => {
                let only_extension = extension_only.contains(&line);
                notes.push(json!({"line":line,"directive":directive(),
                    "kind":if only_extension { "extension-only-group" } else { "crawler-extension" },
                    "interpretation":if only_extension {
                        "Crawl-delay does not close an RFC 9309 group. Adjacent User-agent records can share later access rules."
                    } else { "Google ignores Crawl-delay. Support varies among crawlers." },
                    "recommendation":"Use explicit access rules to separate groups, and check which crawler honors the delay."}));
            }
            "user-agent" | "allow" | "disallow" | "sitemap" => {}
            _ => {
                let (interpretation, recommendation) = if key == "noindex" {
                    ("Google does not use Noindex directives in robots.txt.", "Use an appropriate robots meta tag or X-Robots-Tag on crawlable responses to communicate noindex.")
                } else {
                    (
                        "This is outside the RFC 9309 access rules. Provider behavior can differ.",
                        "Check whether the intended crawler supports this directive.",
                    )
                };
                notes.push(json!({"line":line,"directive":directive(),"kind":"unsupported-access-directive","interpretation":interpretation,
                    "recommendation":recommendation}));
            }
        }
    }
    let root = url.join("/").expect("HTTP document origin");
    report["notes"] = json!(notes);
    let selected = SEARCH_CRAWLERS.iter().map(|(product, _)| *product).chain(
        products
            .into_iter()
            .filter(|product| {
                groups.iter().any(|group| {
                    group
                        .agents
                        .iter()
                        .any(|agent| agent.eq_ignore_ascii_case(product))
                }) && !SEARCH_CRAWLERS
                    .iter()
                    .any(|(selected, _)| selected.eq_ignore_ascii_case(product))
            })
            .take(9),
    );
    report["crawlerAccess"] = json!(selected.map(|product| {
        let matcher = RobotsMatcher::from_groups(&groups, product, true);
        let site_wide = matcher.rules.iter().any(|rule| !rule.allow && matches!(rule.pattern.as_str(), "/"|"/*"))
            && !matcher.rules.iter().any(|rule| rule.allow);
        json!({"crawler":product,"page":permission(&matcher, &url),"root":permission(&matcher, &root),
            "siteWideRestriction":site_wide,"recommendation":if site_wide {
                Some("Confirm that blocking this crawler across the site is intentional. Narrow the disallow rule if access is needed.")
            } else { None }})
    }).collect::<Vec<_>>());
    report
}

fn evidence_url(url: &Url) -> String {
    let mut url = url.clone();
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.into()
}

fn probe(
    fetcher: &Fetcher,
    start: &Url,
    filter: &UrlFilter,
    policies: &[&RobotsMatcher],
    agent: &str,
    deadline: Instant,
    timeout_ms: u64,
) -> (Value, Vec<u32>) {
    let mut url = start.clone();
    let mut hops = Vec::new();
    let unavailable =
        |hops: Vec<Value>, reason: &str| (json!({"state":reason,"hops":hops}), Vec::new());
    for redirects in 0..=MAX_REDIRECTS {
        if !filter.should_crawl(url.as_str()) || !fetcher.crawl_navigation_allowed(url.as_str()) {
            return unavailable(hops, "outside-scope");
        }
        if policies
            .iter()
            .any(|policy| !policy.is_allowed(url.as_str()))
        {
            return unavailable(hops, "robots-disallowed");
        }
        if policies.iter().any(|policy| {
            policy
                .crawl_delay_seconds
                .is_some_and(|seconds| seconds > 0.)
        }) {
            return unavailable(hops, "crawl-delay");
        }
        if Instant::now() >= deadline {
            return unavailable(hops, "deadline");
        }
        let response = fetcher.request(
            url.as_str(),
            RequestOptions {
                headers: vec![
                    ("User-Agent".into(), agent.into()),
                    (
                        "Accept".into(),
                        "text/html,application/xhtml+xml,*/*;q=0.8".into(),
                    ),
                ],
                follow_redirects: false,
                max_bytes: MAX_BODY_BYTES,
                timeout_ms: Some(timeout_ms.min(3000)),
                retry_rate_limits: false,
                memoize: false,
                abandon_deadline: Some(deadline),
                ..Default::default()
            },
        );
        let Ok(response) = response else {
            return unavailable(hops, "response-unavailable");
        };
        let location = response
            .header("location")
            .and_then(|location| url.join(location).ok())
            .filter(|target| matches!(target.scheme(), "http" | "https"));
        hops.push(json!({"url":evidence_url(&url),"status":response.status,
            "location":location.as_ref().map(evidence_url),
            "contentType":response.header("content-type").map(|value| value.chars().take(160).collect::<String>()),
            "retryAfter":response.header("retry-after").map(|value| value.chars().take(64).collect::<String>()),
            "challengeHeader":response.header("cf-mitigated").is_some_and(|value| value.eq_ignore_ascii_case("challenge"))}));
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            let Some(mut next) = location.filter(|next| {
                next.origin() == start.origin()
                    && next.username().is_empty()
                    && next.password().is_none()
            }) else {
                return unavailable(hops, "redirect-target-unavailable-or-outside-origin");
            };
            if redirects == MAX_REDIRECTS {
                return unavailable(hops, "redirect-limit");
            }
            next.set_fragment(None);
            url = next;
            continue;
        }
        let (state, text) = response_evidence(&response);
        let shingles = if state == "response" && (200..300).contains(&response.status) {
            near_duplicates::shingle_text(&text)
        } else {
            Vec::new()
        };
        return (
            json!({"state":state,"hops":hops,"bodyBytes":response.bytes.len(),
            "bodySha256":format!("{:x}", Sha256::digest(&response.bytes)),
            "primaryTextSample":text.chars().take(160).collect::<String>()}),
            shingles,
        );
    }
    unreachable!("redirect loop returns at the hop limit")
}

fn response_evidence(response: &crate::context::FetchedPage) -> (&'static str, String) {
    let html = response.header("content-type").is_some_and(|media| {
        matches!(
            media
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "text/html" | "application/xhtml+xml"
        )
    });
    let text = if html {
        Context::main_text_from_document(&scraper::Html::parse_document(&response.html))
    } else {
        String::new()
    };
    let state = if response.status == 429
        || response.status == 503 && response.header("retry-after").is_some()
    {
        "rate-limited"
    } else if response
        .header("cf-mitigated")
        .is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
        || html && response.html.contains("/cdn-cgi/challenge-platform/")
    {
        "challenge-signal"
    } else if response.status >= 400 {
        "http-error"
    } else {
        "response"
    };
    (state, text)
}

pub(crate) fn compare(
    page: &Context,
    filter: &UrlFilter,
    deadline: Instant,
    timeout_ms: u64,
    audit_agent: &str,
) -> Value {
    let document = page.document_url();
    let url = if page.url.origin() == document.origin() {
        &page.url
    } else {
        document.as_ref()
    };
    let Some(body) = robots(page) else {
        return json!({"url":evidence_url(url),"state":"robots-unavailable"});
    };
    let rfc = RobotsMatcher::parse(body, true);
    let compatibility = RobotsMatcher::parse(body, false);
    let audit = RobotsMatcher::from_groups(&compatibility, audit_agent, false);
    let browser_policy = RobotsMatcher::from_groups(&rfc, "Mozilla", true);
    let browser_compatibility = RobotsMatcher::from_groups(&compatibility, "Mozilla", false);
    // Keep existing origin restrictions and additionally reject private addresses for the probe.
    let fetcher = page.fetcher.clone().with_network_mode("strict", vec![]);
    let http_path = |response: &Value| {
        response["hops"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|hop| {
                (
                    hop["status"].as_u64(),
                    hop["location"].as_str().map(str::to_owned),
                )
            })
            .collect::<Vec<_>>()
    };
    let (baseline, baseline_text) = probe(
        &fetcher,
        url,
        filter,
        &[&audit, &browser_policy, &browser_compatibility],
        BROWSER,
        deadline,
        timeout_ms,
    );
    let baseline_path = http_path(&baseline);
    let mut rate_limited = baseline["state"] == "rate-limited";
    let comparisons = SEARCH_CRAWLERS.map(|(product, agent)| {
        let policy = RobotsMatcher::from_groups(&rfc, product, true);
        let legacy = RobotsMatcher::from_groups(&compatibility, product, false);
        let (observed, text) = if rate_limited {
            (json!({"state":"host-rate-limited","hops":[]}), Vec::new())
        } else {
            probe(&fetcher, url, filter, &[&audit, &policy, &legacy], agent, deadline, timeout_ms)
        };
        rate_limited |= observed["state"] == "rate-limited";
        let similarity = (baseline_text.len() >= 5 && text.len() >= 5)
            .then(|| near_duplicates::jaccard_sorted(&baseline_text, &text));
        let observed_path = http_path(&observed);
        let different_http_path = (!baseline_path.is_empty() && !observed_path.is_empty())
            .then(|| baseline_path != observed_path);
        let recommendation = match observed["state"].as_str() {
            Some("rate-limited") => Some("Review rate limits for this route and crawler identity."),
            Some("http-error" | "challenge-signal") => {
                Some("Check server, CDN, or bot-protection logs for this response.")
            }
            _ if different_http_path == Some(true) || similarity.is_some_and(|value| value < 0.5) => {
                Some("Review route and content variation for this User-Agent if the difference is unexpected.")
            }
            _ => None,
        };
        json!({"crawler":product,"userAgent":agent,"robots":permission(&policy,url),
            "differentHttpPath":different_http_path,
            "primaryTextSimilarity":similarity,"primaryTextDifference":similarity.map(|similarity| similarity < 0.5),
            "observed":observed,"recommendation":recommendation})
    });
    json!({"url":evidence_url(url),"state":"sampled","hostRateLimited":rate_limited,"browserUserAgent":BROWSER,"browser":baseline,"crawlers":comparisons})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn robots_groups_ignore_extensions_for_rfc_access_and_report_the_source_line() {
        let mut page = Context::from_html("https://example.test/", "<main>Home</main>");
        page.robots_response_status = Some(200);
        page.robots_txt = Some(
            "User-agent: Googlebot\nCrawl-delay: 5\nUser-agent: *\nDisallow: /\n\
             User-agent: GOOGLEBOT\nAllow: /guide\nUser-agent: OAI-SearchBo\nNoindex: /"
                .into(),
        );
        let report = robots_report(&page);
        assert_eq!(report["crawlerAccess"][0]["root"]["directive"]["line"], 4);
        assert_eq!(
            report["crawlerAccess"][0]["root"]["matchedGroup"],
            "googlebot"
        );
        assert_eq!(report["crawlerAccess"][0]["siteWideRestriction"], false);
        assert_eq!(report["crawlerAccess"][2]["root"]["matchedGroup"], "*");
        assert_eq!(report["crawlerAccess"][2]["siteWideRestriction"], true);
        let notes = report["notes"].as_array().unwrap();
        assert_eq!(notes[0]["kind"], "extension-only-group");
        assert_eq!(notes[1]["suggestedToken"], "OAI-SearchBot");
        assert_eq!(notes[2]["line"], 8);
        let robots = page.robots_txt.as_deref().unwrap();
        let matcher = RobotsMatcher::for_product(robots, "Googlebot");
        assert!(matcher.is_allowed("https://example.test/guide"));
    }

    #[test]
    fn robots_denials_skip_http_probes_and_unknown_policy_stays_unknown() {
        let mut page = Context::from_html("https://example.test/", "<main>Home</main>");
        let filter = UrlFilter::new(Default::default()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        let run = |page: &Context| compare(page, &filter, deadline, 1000, "Sonjoo");
        assert_eq!(run(&page)["state"], "robots-unavailable");
        page.robots_response_status = Some(200);
        page.robots_txt = Some("User-agent: *\nDisallow: /\n".into());
        let report = run(&page);
        assert_eq!(report["browser"]["state"], "robots-disallowed");
        assert_eq!(report["crawlers"][0]["robots"]["state"], "disallowed");
        assert_eq!(
            report["crawlers"][0]["observed"]["state"],
            "robots-disallowed"
        );
        assert!(report["crawlers"][0]["primaryTextSimilarity"].is_null());
    }

    #[test]
    fn http_errors_rate_limits_and_challenge_evidence_are_distinct() {
        let mut response = crate::context::FetchedPage {
            url: Url::parse("https://example.test/").unwrap(),
            status: 403,
            headers: Default::default(),
            bytes: Vec::new(),
            html: String::new(),
            redirect_chain: Vec::new(),
            response_time_ms: 0.,
        };
        assert_eq!(response_evidence(&response).0, "http-error");
        response
            .headers
            .insert("cf-mitigated".into(), "challenge".into());
        assert_eq!(response_evidence(&response).0, "challenge-signal");
        response.status = 429;
        assert_eq!(response_evidence(&response).0, "rate-limited");
    }
}
