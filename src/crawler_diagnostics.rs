use super::{RobotsMatcher, robots_lines, valid_robots_product_token};
use crate::{
    context::{Context, RequestOptions},
    rules::{
        group2::{constants, near_duplicates},
        group4::{PrimaryText, changed_blocks},
    },
    url_filter::UrlFilter,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Instant;
use url::Url;

#[path = "slash_pairs.rs"]
pub(crate) mod slash_pairs;
const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub(crate) const MAX_PAGES: usize = 2;
pub(crate) const MAX_REQUESTS: usize = 24;
const MAX_ROBOTS: usize = 500 * 1024;
const MAX_ALLOW_CHECKS: usize = 24;
const MAX_BODY_BYTES: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 2;

pub(crate) fn crawler_agents() -> &'static Value {
    constants("geo/ai-bot-access.ts", "HTTP_USER_AGENTS")
}

pub(crate) fn robots(context: &Context) -> Option<&str> {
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

pub(super) fn permission(matcher: &RobotsMatcher, url: &Url) -> Value {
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

fn site_wide_restriction(matcher: &RobotsMatcher) -> (bool, Option<&'static str>) {
    let blanket = matcher
        .rules
        .iter()
        .filter(|rule| rule.site_wide)
        .max_by_key(|rule| (rule.specificity, rule.allow));
    if blanket.is_none_or(|rule| rule.allow) {
        return (false, None);
    }

    let mut possible_exception = false;
    for (index, rule) in matcher.rules.iter().filter(|rule| rule.allow).enumerate() {
        if index == MAX_ALLOW_CHECKS {
            possible_exception = true;
            break;
        }
        let exact = rule.pattern.strip_suffix('$');
        let path = exact.unwrap_or_else(|| rule.pattern.trim_end_matches('*'));
        if path.contains('*') {
            possible_exception = true;
            continue;
        }

        match matcher.deciding_path_rule(path) {
            Some(winner) if winner.allow => {
                return (
                    false,
                    Some(
                        "A catch-all Disallow is present with an effective Allow exception. Check whether other important URLs are blocked.",
                    ),
                );
            }
            // An unanchored winner also matches every extension of the tested path.
            Some(winner) if exact.is_some() || !winner.pattern.ends_with('$') => {}
            _ => possible_exception = true,
        }
    }

    if possible_exception {
        (
            false,
            Some(
                "A catch-all Disallow is present. Some Allow exceptions could not be verified. Check which URLs this crawler can access.",
            ),
        )
    } else {
        (
            true,
            Some(
                "Confirm that blocking this crawler across the site is intentional. Narrow the disallow rule if access is needed.",
            ),
        )
    }
}

pub(crate) const POLICY_PROFILES: [(&str, &str); 6] = [
    ("Googlebot-Image", "Google Images"),
    ("Storebot-Google", "Google Shopping"),
    ("YandexBot", "Yandex"),
    ("Baiduspider", "Baidu"),
    ("Yeti", "Naver"),
    ("SeznamBot", "Seznam"),
];
pub(crate) fn robots_report(context: &Context) -> Value {
    let url = context.document_url();
    let mut report = json!({"url":url.join("/robots.txt").ok(), "statusCode":context.robots_response_status,
        "interpretation":"RFC 9309 access rules. Providers may handle extensions differently."});
    let Some(body) = robots(context).filter(|_| context.robots_response_status == Some(200)) else {
        report["state"] = json!("unavailable");
        return report;
    };
    report["state"] = json!("observed");
    let groups = RobotsMatcher::parse(body, true);
    let known = constants("geo/ai-bot-access.ts", "AI_BOTS_BY_PURPOSE");
    let agents = crawler_agents();
    let agents = agents.as_object().expect("registered crawler User-Agents");
    // Policy profiles do not add simulated HTTP requests.
    let profiles = agents
        .keys()
        .map(String::as_str)
        .chain(POLICY_PROFILES.map(|v| v.0));
    let mut products: Vec<_> = profiles.clone().collect();
    for purpose in ["citation", "training"] {
        products.extend(
            known[purpose]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
    }
    products.sort_unstable();
    products.dedup();
    let extension_only: std::collections::HashSet<_> = RobotsMatcher::parse(body, false)
        .into_iter()
        .filter(|group| !group.has_access_directive)
        .filter_map(|group| group.delay_line)
        .collect();
    let mut notes = Vec::new();
    for (index, raw) in robots_lines(body).enumerate() {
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
            "user-agent" if !valid_robots_product_token(value) => {
                notes.push(json!({"line":line,"directive":directive(),"kind":"malformed-crawler-token",
                    "value":value.chars().take(256).collect::<String>(),
                    "interpretation":"This User-agent record is ignored for robots matching.",
                    "recommendation":"Use the crawler's documented product token without the version, or * for the wildcard group."}));
            }
            "user-agent"
                if value.len() <= 32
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
                    (
                        "Google does not use Noindex directives in robots.txt.",
                        "Use an appropriate robots meta tag or X-Robots-Tag on crawlable responses to communicate noindex.",
                    )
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
    let selected = profiles.clone().chain(
        products
            .into_iter()
            .filter(|product| {
                groups.iter().any(|group| {
                    group
                        .agents
                        .iter()
                        .any(|agent| agent.eq_ignore_ascii_case(product))
                }) && !profiles
                    .clone()
                    .any(|selected| selected.eq_ignore_ascii_case(product))
            })
            .take(5),
    );
    report["crawlerAccess"] = json!(selected.map(|product| {
        let matcher = RobotsMatcher::from_groups(&groups, product, true);
        let (site_wide, recommendation) = site_wide_restriction(&matcher);
        json!({"crawler":product,"page":permission(&matcher, &url),"root":permission(&matcher, &root),
            "siteWideRestriction":site_wide,"recommendation":recommendation})
    }).collect::<Vec<_>>());
    report
}

pub(crate) fn evidence_url(url: &Url) -> String {
    let mut url = url.clone();
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.as_str().chars().take(2048).collect()
}

struct Probe {
    canonical_targets: std::collections::BTreeSet<(String, Url)>,
    evidence: Value,
    path: Option<Vec<(u16, Option<Url>)>>,
    text: Option<PrimaryText>,
}

impl Probe {
    fn skipped(hops: Vec<Value>, reason: &str) -> Self {
        Self {
            canonical_targets: Default::default(),
            evidence: json!({"state":reason,"hops":hops}),
            path: None,
            text: None,
        }
    }

    fn complete(&self) -> bool {
        self.path.is_some() && self.evidence["bodyState"] != "unavailable"
    }
}

fn probe(
    page: &Context,
    start: &Url,
    filter: &UrlFilter,
    policies: &[&RobotsMatcher],
    agent: &str,
    time: (Instant, u64),
    requests: &mut usize,
) -> Probe {
    let fetcher = page.fetcher.diagnostic_client(start);
    let (deadline, timeout_ms) = time;
    let mut url = start.clone();
    let mut hops = Vec::new();
    let mut path = Vec::new();
    for redirects in 0..=MAX_REDIRECTS {
        if fetcher.cancelled() {
            return Probe::skipped(hops, "cancelled");
        }
        if Instant::now() >= deadline {
            return Probe::skipped(hops, "deadline");
        }
        if *requests == 0 {
            return Probe::skipped(hops, "request-limit");
        }
        if !filter.should_crawl(url.as_str()) || !fetcher.crawl_navigation_allowed(url.as_str()) {
            return Probe::skipped(hops, "outside-scope");
        }
        if policies
            .iter()
            .any(|policy| !policy.is_allowed(url.as_str()))
        {
            return Probe::skipped(hops, "robots-disallowed");
        }
        if policies.iter().any(|policy| {
            policy
                .crawl_delay_seconds
                .is_some_and(|seconds| seconds > 0.)
        }) {
            return Probe::skipped(hops, "crawl-delay");
        }
        *requests -= 1;
        let response = fetcher.observe_response(
            url.as_str(),
            RequestOptions {
                headers: vec![
                    ("User-Agent".into(), agent.into()),
                    (
                        "Accept".into(),
                        "text/html,application/xhtml+xml,*/*;q=0.8".into(),
                    ),
                ],
                max_bytes: MAX_BODY_BYTES,
                timeout_ms: Some(timeout_ms.min(3000)),
                abandon_deadline: Some(deadline),
                ..Default::default()
            },
        );
        let Ok((response, body_read)) = response else {
            return Probe::skipped(
                hops,
                if Instant::now() >= deadline {
                    "deadline"
                } else {
                    "response-unavailable"
                },
            );
        };
        let location = response
            .header("location")
            .and_then(|location| url.join(location).ok())
            .filter(|target| matches!(target.scheme(), "http" | "https"));
        hops.push(json!({"observedAt":jiff::Timestamp::now().to_string(),"url":evidence_url(&url),"status":response.status,
            "location":location.as_ref().map(evidence_url),
            "contentType":response.header("content-type").map(|value| value.chars().take(160).collect::<String>()),
            "retryAfter":response.header("retry-after").map(|value| value.chars().take(64).collect::<String>()),
            "challengeHeader":response.header("cf-mitigated").is_some_and(|value| value.eq_ignore_ascii_case("challenge"))}));
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            if response.header("retry-after").is_some() {
                // A redirect with Retry-After cannot be followed immediately.
                return Probe::skipped(hops, "rate-limited");
            }
            let Some(mut next) = location.filter(|next| {
                next.origin() == start.origin()
                    && next.username().is_empty()
                    && next.password().is_none()
            }) else {
                return Probe::skipped(hops, "redirect-target-unavailable-or-outside-origin");
            };
            if redirects == MAX_REDIRECTS {
                return Probe::skipped(hops, "redirect-limit");
            }
            path.push((response.status, Some(next.clone())));
            next.set_fragment(None);
            url = next;
            continue;
        }
        path.push((response.status, None));
        let Ok(_lease) = page.admit_probe(&response) else {
            return Probe::skipped(hops, "resource-exhausted");
        };
        let (state, text) = response_evidence(&response, body_read);
        let mut evidence = json!({"state":if state=="challenge-signal" && response.status>=400 {"http-error"}else{state},"hops":hops,"finalUrl":evidence_url(&url),"status":response.status,
            "bodyState":if body_read {"observed"} else if state == "rate-limited" {"skipped-rate-limit"} else {"unavailable"}});
        if state == "challenge-signal" {
            evidence["challengeEvidence"] = json!(if response
                .header("cf-mitigated")
                .is_some_and(|s| s.eq_ignore_ascii_case("challenge"))
            {
                "Provider challenge header"
            } else {
                "Challenge markup with a verification prompt or provider challenge form"
            });
        }
        if body_read {
            evidence["bodyBytes"] = json!(response.bytes.len());
            evidence["bodySha256"] = json!(hex::encode(Sha256::digest(&response.bytes)));
        }
        let mut canonical_targets = Default::default();
        if let Some(text) = &text {
            evidence["indexDeclarations"] = probe_directives(&response, &mut canonical_targets);
            evidence["primaryTextSample"] = json!(
                text.blocks
                    .first()
                    .map(|block| block.chars().take(160).collect::<String>())
            );
            evidence["primaryTextSampleComplete"] = json!(text.complete);
        }
        evidence["primaryTextState"] = json!(match &text {
            None => "unavailable",
            Some(sample) if !sample.complete => "incomplete",
            Some(sample) if sample.blocks.is_empty() => "empty",
            Some(_) => "observed",
        });
        return Probe {
            canonical_targets,
            evidence,
            path: Some(path),
            text,
        };
    }
    unreachable!("redirect loop returns at the hop limit")
}

fn interstitial(document: &scraper::Html) -> bool {
    static MARKER: std::sync::LazyLock<scraper::Selector> = std::sync::LazyLock::new(|| {
        scraper::Selector::parse(
        "form#challenge-form, .g-recaptcha, .h-captcha, .cf-turnstile, iframe[src*='captcha' i], script[src*='/challenge-platform/']").unwrap()
    });
    static NORMAL_FORM: std::sync::LazyLock<scraper::Selector> = std::sync::LazyLock::new(|| {
        scraper::Selector::parse(
            "form textarea:not([name*=captcha i],[hidden]), form input:not([type=hidden i],[type=submit i],[name*=captcha i])",
        )
        .unwrap()
    });
    if document.select(&MARKER).next().is_none() || document.select(&NORMAL_FORM).next().is_some() {
        return false;
    }
    let text = Context::main_text_from_document(document).to_lowercase();
    text.len() < 350
        && [
            "verify you are human",
            "verify that you are human",
            "checking your browser",
            "complete the captcha",
            "security verification",
            "just a moment",
        ]
        .iter()
        .any(|prompt| text.contains(prompt))
}

fn comparable_text(document: &scraper::Html) -> PrimaryText {
    static VOLATILE: std::sync::LazyLock<scraper::Selector> = std::sync::LazyLock::new(|| {
        scraper::Selector::parse(
        "time[datetime], [role=banner], [aria-roledescription=carousel i], .rotating-banner, .timestamp").unwrap()
    });
    static TIMESTAMP: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)^(?:(?:last )?updated:?\s*)?\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(?::\d{2})?Z?$",
        )
        .unwrap()
    });
    let mut sample = PrimaryText::filtered(document, |el| VOLATILE.matches(&el));
    sample.blocks.retain(|block| !TIMESTAMP.is_match(block));
    sample
}

fn challenge_markup(status: u16, document: Option<&scraper::Html>) -> bool {
    if let Some(document) = document {
        static SCRIPT: std::sync::LazyLock<scraper::Selector> = std::sync::LazyLock::new(|| {
            scraper::Selector::parse("script[src*='/cdn-cgi/challenge-platform/']")
                .expect("static selector")
        });
        static FORM: std::sync::LazyLock<scraper::Selector> = std::sync::LazyLock::new(|| {
            scraper::Selector::parse("form#challenge-form").expect("static selector")
        });
        if (document.select(&SCRIPT).next().is_some() && document.select(&FORM).next().is_some())
            || (status == 200 && interstitial(document))
        {
            return true;
        }
    }
    false
}

fn probe_directives(
    response: &crate::context::FetchedPage,
    targets: &mut std::collections::BTreeSet<(String, Url)>,
) -> Value {
    use crate::rules::group1::{link_target_for_relation, split_link_header};
    let document = scraper::Html::parse_document(&response.html);
    let base = crate::context::discovery_base(&document, &response.url);
    let mut entries = std::collections::BTreeSet::new();
    let mut canonical = |source: &str, base: &Url, href: &str| {
        let dest = base.join(href).ok().filter(|url| {
            matches!(url.scheme(), "http" | "https")
                && !href.trim().is_empty()
                && url.username().is_empty()
                && url.password().is_none()
        });
        if let Some(mut url) = dest.clone() {
            url.set_fragment(None);
            targets.insert((source.into(), url));
        }
        entries.insert(format!(
            "{source} canonical {}",
            dest.as_ref()
                .map(evidence_url)
                .as_deref()
                .unwrap_or("invalid")
        ));
    };
    for (index, tag) in document
        .select(&scraper::Selector::parse("head link[rel~=canonical i][href]").unwrap())
        .enumerate()
    {
        if index >= 16 {
            return Value::Null;
        }
        canonical("HTML", &base, tag.attr("href").unwrap());
    }
    for (index, target) in split_link_header(response.header("link").unwrap_or(""), ',')
        .filter_map(|s| link_target_for_relation(s, "canonical"))
        .enumerate()
    {
        if index >= 16 {
            return Value::Null;
        }
        canonical("HTTP", &response.url, target);
    }
    let mut note = |source: &str, agent: &str, raw: &str| {
        for token in crate::engine::robots_directive_tokens(raw) {
            if matches!(
                token.as_str(),
                "index"
                    | "noindex"
                    | "all"
                    | "none"
                    | "follow"
                    | "nofollow"
                    | "nosnippet"
                    | "noimageindex"
            ) {
                entries.insert(format!("{source} {} {token}", agent.to_ascii_lowercase()));
            }
        }
    };
    for tag in document.select(&scraper::Selector::parse("head meta[name][content]").unwrap()) {
        let agent = tag.attr("name").unwrap();
        if agent.eq_ignore_ascii_case("robots")
            || crawler_agents()
                .as_object()
                .unwrap()
                .keys()
                .any(|a| agent.eq_ignore_ascii_case(a))
        {
            note("meta", agent, tag.attr("content").unwrap());
        }
    }
    for (agent, value) in
        crate::engine::robots_header_values(response.header("x-robots-tag").unwrap_or(""))
    {
        let name = agent.unwrap_or("robots");
        if name.len() < 48 {
            note("X-Robots-Tag", name, value);
        }
    }
    if entries.len() > 48 {
        Value::Null
    } else {
        json!(entries)
    }
}

fn response_evidence(
    response: &crate::context::FetchedPage,
    body_read: bool,
) -> (&'static str, Option<PrimaryText>) {
    if response.status == 429 || response.status == 503 && response.header("retry-after").is_some()
    {
        return ("rate-limited", None);
    }
    if response
        .header("cf-mitigated")
        .is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
    {
        return ("challenge-signal", None);
    }
    let html = body_read
        && response.header("content-type").is_some_and(|media| {
            let media = media.split(';').next().unwrap_or("").trim();
            media.eq_ignore_ascii_case("text/html")
                || media.eq_ignore_ascii_case("application/xhtml+xml")
        });
    let document = html.then(|| scraper::Html::parse_document(&response.html));
    if challenge_markup(response.status, document.as_ref()) {
        return ("challenge-signal", None);
    }
    if response.status >= 400 {
        ("http-error", None)
    } else {
        (
            "response",
            document
                .filter(|_| {
                    response.status == 200
                        && response.header("content-range").is_none()
                        && std::str::from_utf8(&response.bytes).is_ok()
                })
                .as_ref()
                .map(comparable_text),
        )
    }
}

fn compare_evidence(
    baseline: &Probe,
    baseline_shingles: &[u32],
    observed: &Probe,
    row: &mut Value,
) {
    let visitor = baseline.evidence["state"] == "challenge-signal"
        || baseline.evidence["challengeEvidence"].is_string();
    let bot = observed.evidence["state"] == "challenge-signal"
        || observed.evidence["challengeEvidence"].is_string();
    if visitor || bot {
        row["challengeScope"] = json!(if (!visitor
            && (!baseline.complete() || baseline.text.is_none()))
            || (!bot && (!observed.complete() || observed.text.is_none()))
        {
            "inconclusive"
        } else if visitor && bot {
            "shared"
        } else if bot {
            "crawler-only"
        } else {
            "browser-only"
        });
    }
    // Compare complete destinations while their query and fragment are still available.
    row["differentHttpPath"] = json!(
        baseline
            .path
            .as_ref()
            .zip(observed.path.as_ref())
            .map(|(a, b)| a != b)
    );
    row["contentSource"] = json!("initial-html");
    if [&baseline, &observed]
        .iter()
        .any(|probe| probe.path.as_ref().is_some_and(|path| path.len() > 1))
    {
        row["contentState"] = json!("redirect");
        row["primaryTextDifference"] = Value::Null;
        row["primaryTextSimilarity"] = Value::Null;
        return;
    }
    let pair = baseline
        .text
        .as_ref()
        .zip(observed.text.as_ref())
        .filter(|(a, b)| a.complete && b.complete);
    let Some((before, after)) = pair else {
        row["contentState"] = json!("inconclusive");
        row["primaryTextSimilarity"] = Value::Null;
        row["primaryTextDifference"] = Value::Null;
        return;
    };
    row["contentState"] = json!("compared");
    if before.blocks.join(" ") == after.blocks.join(" ") {
        row["primaryTextDifference"] = json!(false);
        row["primaryTextChanges"] = json!({"addedBlocks":0,"removedBlocks":0,"addedExamples":[],"removedExamples":[],"interpretation":"observed-advisory"});
        row["primaryTextSimilarity"] = json!((baseline_shingles.len() >= 5).then_some(1.0));
        return;
    }
    let (added, added_examples) = changed_blocks(after, before);
    let (removed, removed_examples) = changed_blocks(before, after);
    row["primaryTextDifference"] = json!(added != 0 || removed != 0);
    row["primaryTextChanges"] = json!({"addedBlocks":added,"removedBlocks":removed,
        "addedExamples":added_examples,"removedExamples":removed_examples,"interpretation":"observed-advisory"});
    let after_shingles = near_duplicates::shingle_text(&after.blocks.join(" "));
    row["primaryTextSimilarity"] = json!(
        (baseline_shingles.len() >= 5 && after_shingles.len() >= 5)
            .then(|| near_duplicates::jaccard_sorted(baseline_shingles, &after_shingles))
    );
}

fn missing_marker(text: &PrimaryText) -> Option<&str> {
    if !text.complete {
        return None;
    }
    text.blocks.iter().take(6).filter(|line|line.len()<=300).find_map(|line| {
        crate::rules::compiled_regex(r"(?i)(^\s*(?:error\s*)?404\b|\b(?:page|product|article) (?:was )?not found\b|صفحه (?:مورد نظر )?یافت نشد|página não encontrada|sayfa bulunamadı|seite nicht gefunden|page introuvable)").find(line).map(|m|m.as_str())
    })
}

fn missing_assessment(evidence: &Value, text: Option<&PrimaryText>, base: &Url) -> &'static str {
    if evidence["challengeEvidence"].is_string()
        || matches!(
            evidence["state"].as_str(),
            Some("challenge-signal" | "rate-limited")
        )
    {
        "Inconclusive"
    } else if matches!(evidence["status"].as_u64(), Some(404 | 410)) {
        "Missing"
    } else if evidence["hops"].as_array().is_some_and(|h| h.len() > 1)
        && base
            .join("/")
            .is_ok_and(|root| evidence["finalUrl"] == evidence_url(&root))
    {
        "Homepage redirect"
    } else if evidence["status"] == 200 && text.and_then(missing_marker).is_some() {
        "Suspected soft 404"
    } else {
        "Inconclusive"
    }
}

#[test]
fn missing_assessment_separates_error_templates_from_ambiguous_responses() {
    let url = Url::parse("https://example.test/products/").unwrap();
    let observed = json!({"status":200});
    let text = PrimaryText {
        complete: true,
        blocks: vec!["Store".into(), "صفحه یافت نشد".into()],
    };
    assert_eq!(missing_marker(&text), Some("صفحه یافت نشد"));
    for status in [404, 410] {
        assert_eq!(
            missing_assessment(&json!({"status":status}), None, &url),
            "Missing"
        );
    }
    assert_eq!(
        missing_assessment(&observed, Some(&text), &url),
        "Suspected soft 404"
    );
    assert_eq!(
        missing_assessment(
            &json!({"status":200,"state":"challenge-signal"}),
            Some(&text),
            &url
        ),
        "Inconclusive"
    );
    assert_eq!(
        missing_assessment(
            &json!({"status":200,"hops":[1,2],"finalUrl":evidence_url(&url.join("/").unwrap())}),
            None,
            &url
        ),
        "Homepage redirect"
    );
    for (complete, line) in [
        (true, "All products"),
        (false, "Page not found"),
        (true, "Buy model 404 today"),
    ] {
        assert_eq!(
            missing_assessment(
                &observed,
                Some(&PrimaryText {
                    complete,
                    blocks: vec![line.into()]
                }),
                &url
            ),
            "Inconclusive"
        );
    }
}

pub(crate) fn missing_routes(
    page: &Context,
    prefixes: &[Value],
    filter: &UrlFilter,
    agent: &str,
    requests: &mut usize,
) -> Vec<Value> {
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    let deadline = page
        .fetcher
        .crawl_deadline
        .map_or(deadline, |end| end.min(deadline));
    let policy = robots(page).map(|body| RobotsMatcher::new(body, agent));
    let mut results = vec![];
    for prefix in prefixes.iter().take(4).filter_map(Value::as_str) {
        let base = page.document_url();
        let Some(mut url) = base.join(prefix).ok().filter(|url| {
            prefix.starts_with('/')
                && !prefix.starts_with("//")
                && prefix.len() <= 256
                && !prefix.contains(['?', '#', '\\'])
                && url.origin() == base.origin()
        }) else {
            results.push(json!({"state":"Use a same-origin path such as /products/","prefix":format!("Input {}",results.len()+1)}));
            continue;
        };
        let Some(policy) = &policy else {
            results.push(json!({"state":"robots unavailable","prefix":prefix}));
            continue;
        };
        let path = format!(
            "{}/sonjoo-missing-{:016x}",
            url.path().trim_end_matches('/'),
            rand::random::<u64>()
        );
        url.set_path(&path);
        let sample = probe(
            page,
            &url,
            filter,
            &[policy],
            agent,
            (deadline, 2500),
            requests,
        );
        let mut evidence = sample.evidence;
        let rate = evidence["state"] == "rate-limited";
        let result = missing_assessment(&evidence, sample.text.as_ref(), &base);
        if result == "Suspected soft 404" {
            evidence["primaryTextSample"] = json!(sample.text.as_ref().and_then(missing_marker));
        }
        evidence["assessment"] = json!(result);
        evidence["prefix"] = json!(prefix);
        evidence["tested"] = json!(evidence_url(&url));
        results.push(evidence);
        if rate || *requests == 0 {
            break;
        }
    }
    results
}

pub(crate) fn compare(
    page: &Context,
    filter: &UrlFilter,
    deadline: Instant,
    timeout_ms: u64,
    audit_agent: &str,
    selected: &[Value],
    requests: &mut usize,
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
    let time = (deadline, timeout_ms);
    let rfc = RobotsMatcher::parse(body, true);
    let compatibility = RobotsMatcher::parse(body, false);
    let audit = RobotsMatcher::from_groups(&compatibility, audit_agent, false);
    let browser_policy = RobotsMatcher::from_groups(&rfc, "Mozilla", true);
    let browser_compatibility = RobotsMatcher::from_groups(&compatibility, "Mozilla", false);
    let baseline = probe(
        page,
        url,
        filter,
        &[&audit, &browser_policy, &browser_compatibility],
        BROWSER,
        time,
        requests,
    );
    let baseline_shingles = baseline
        .text
        .as_ref()
        .filter(|text| text.complete)
        .map_or_else(Vec::new, |text| {
            near_duplicates::shingle_text(&text.blocks.join(" "))
        });
    let mut rate_limited = baseline.evidence["state"] == "rate-limited";
    let mut complete = baseline.complete();
    let mut observed_any = baseline.evidence["hops"]
        .as_array()
        .is_some_and(|hops| !hops.is_empty());
    let agents = crawler_agents();
    let comparisons: Vec<_> = agents.as_object().expect("registered crawler User-Agents").iter().filter(|(name,_)|selected.is_empty() || selected.iter().any(|item|item.as_str()==Some(name.as_str()))).map(|(product, agent)| {
        let agent = agent.as_str().expect("registered User-Agent");
        let policy = RobotsMatcher::from_groups(&rfc, product, true);
        let legacy = RobotsMatcher::from_groups(&compatibility, product, false);
        let observed = if rate_limited {
            Probe::skipped(vec![], "host-rate-limited")
        } else {
            probe(page, url, filter, &[&audit, &policy, &legacy], agent, time, requests)
        };
        rate_limited |= observed.evidence["state"] == "rate-limited";
        complete &= observed.complete();
        observed_any |= observed.evidence["hops"].as_array().is_some_and(|hops| !hops.is_empty());
        let mut comparison = json!({"crawler":product,"userAgent":agent,
            "userAgentMode": if agent.eq_ignore_ascii_case(product) { "product-token-simulation" } else { "documented-header-simulation" },
            "robots":permission(&policy,url)});
        compare_evidence(&baseline, &baseline_shingles, &observed, &mut comparison);
        let left=&baseline.evidence["indexDeclarations"];
        let right=&observed.evidence["indexDeclarations"];
        let scoped=format!(" {} ",product.to_ascii_lowercase());
        comparison["indexComparison"]=json!(if comparison["contentState"]!="compared"|| !left.is_array()|| !right.is_array(){
            "Inconclusive"
        } else if left!=right {"Response declarations differ"}
        else if baseline.canonical_targets!=observed.canonical_targets {"Canonical targets differ in redacted details"}
        else if left.as_array().unwrap().iter().any(|entry|entry.as_str().is_some_and(|s|s.contains(&scoped))){
            "Same declarations with crawler-specific scope"
        }else{"Same declarations"});
        let recommendation = match observed.evidence["state"].as_str() {
            Some("rate-limited") => Some("Review rate limits for this route and crawler identity."),
            Some("http-error" | "challenge-signal") => Some("Check server, CDN, or bot-protection logs for this response."),
            _ if comparison["differentHttpPath"] == true || comparison["primaryTextDifference"] == true => {
                Some("Review route and content variation for this User-Agent if the difference is unexpected.")
            }
            _ => None,
        };
        comparison["observed"] = observed.evidence;
        comparison["recommendation"] = json!(recommendation);
        comparison
    }).collect();
    json!({"url":evidence_url(url),"state":if complete {"complete"} else if observed_any {"partial"} else {"unmeasured"},
        "hostRateLimited":rate_limited,"browserUserAgent":BROWSER,"browser":baseline.evidence,"crawlers":comparisons})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn query_only_canonical_changes_survive_redaction() {
        let read = |query: &str| {
            let response = crate::context::FetchedPage {
                url: Url::parse("https://site.test/a").unwrap(),
                status: 200,
                bytes: vec![],
                headers: Default::default(),
                response_time_ms: 0.,
                redirect_chain: vec![],
                html: format!("<link rel=canonical href='?key={query}'>"),
            };
            let mut keys = Default::default();
            let evidence = probe_directives(&response, &mut keys);
            (evidence, keys)
        };
        let (a, left) = read("private");
        let (b, right) = read("updated");
        assert_eq!(a, b);
        assert!(!a.to_string().contains("private"));
        assert_ne!(left, right);
        let (overflow, _) = read(&"x'><link rel=canonical href='?key=".repeat(17));
        assert!(
            overflow.is_null(),
            "A partial sample cannot establish agreement"
        );
    }

    #[test]
    fn storebot_has_its_own_policy_and_falls_back_only_to_the_wildcard() {
        let access = |path: &str, body: &str, crawler: &str| {
            let mut page = Context::from_html(&format!("https://example.test{path}"), "");
            page.robots_response_status = Some(200);
            page.robots_txt = Some(body.into());
            robots_report(&page)["crawlerAccess"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["crawler"] == crawler)
                .unwrap()
                .clone()
        };
        let store = "Storebot-Google";
        let all = "User-agent: Storebot-Google\nDisallow: /";
        let row = access("/shop", all, store);
        assert_eq!(row["siteWideRestriction"], true);
        assert_eq!(row["root"]["matchedGroup"], "storebot-google");
        assert_eq!(row["root"]["directive"]["line"], 2);
        for crawler in ["Googlebot", "Googlebot-Image"] {
            assert_eq!(access("/shop", all, crawler)["page"]["state"], "allowed");
        }
        let paths = "User-agent: Storebot-Google\nDisallow: /shop\nAllow: /shop/open";
        let row = access("/shop/cart", paths, store);
        assert_eq!(row["siteWideRestriction"], false);
        assert_eq!(row["root"]["state"], "allowed");
        assert_eq!(row["page"]["state"], "disallowed");
        assert_eq!(row["page"]["directive"]["value"], "/shop");
        let allowed = access("/shop/open", paths, store);
        assert_eq!(allowed["page"]["state"], "allowed");
        assert_eq!(allowed["page"]["directive"]["line"], 3);
        let google = "User-agent: Googlebot\nDisallow: /";
        assert_eq!(access("/shop", google, store)["page"]["state"], "allowed");
        let fallback = access("/shop", "User-agent: *\nDisallow: /shop", store);
        assert_eq!(fallback["page"]["matchedGroup"], "*");
        assert_eq!(fallback["page"]["state"], "disallowed");
        let mut page = Context::from_html("https://example.test/shop", "");
        for status in [None, Some(404), Some(503)] {
            page.robots_response_status = status;
            let report = robots_report(&page);
            assert_eq!(report["state"], "unavailable");
            assert!(report.get("crawlerAccess").is_none());
        }
    }

    #[test]
    fn robots_report_preserves_malformed_tokens_and_the_effective_group() {
        let mut page = Context::from_html("https://example.test/second", "<main>Home</main>");
        page.robots_response_status = Some(200);
        page.robots_txt = Some(
            "User-agent: *\r\nDisallow: /private\r\nUser-agent: Googlebot2\r\nDisallow: /second\r\n"
                .into(),
        );
        let report = robots_report(&page);
        let note = &report["notes"][0];
        assert_eq!(note["kind"], "malformed-crawler-token");
        assert_eq!(note["value"], "Googlebot2");
        assert_eq!(note["directive"], "User-agent: Googlebot2");
        assert_eq!(note["line"], 3);
        let google = report["crawlerAccess"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["crawler"] == "Googlebot")
            .unwrap();
        assert_eq!(google["page"]["state"], "disallowed");
        assert_eq!(google["page"]["directive"]["line"], 4);
    }

    #[test]
    fn robots_report_normalizes_blanket_disallows_and_respects_allow_exceptions() {
        let mut page = Context::from_html("https://example.test/public", "<main>Home</main>");
        page.robots_response_status = Some(200);
        for pattern in ["/", "/*", "/**"] {
            for (exception, page_state, root_state) in [
                ("", "disallowed", "disallowed"),
                ("Allow: /public\n", "allowed", "disallowed"),
                ("Allow: /\n", "allowed", "allowed"),
            ] {
                page.robots_txt = Some(format!("User-agent: *\nDisallow: {pattern}\n{exception}"));
                let report = robots_report(&page);
                let row = &report["crawlerAccess"][0];
                assert_eq!(row["siteWideRestriction"], exception.is_empty());
                assert_eq!(row["page"]["state"], page_state);
                assert_eq!(row["root"]["state"], root_state);
                if root_state == "disallowed" {
                    assert_eq!(row["root"]["directive"]["value"], pattern);
                }
            }
        }
    }

    #[test]
    fn robots_report_distinguishes_ineffective_and_unresolved_allow_exceptions() {
        let mut page = Context::from_html("https://example.test/public", "<main>Home</main>");
        page.robots_response_status = Some(200);
        for (rules, restricted, page_state, recommendation) in [
            (
                "Allow: /public$\nDisallow: /public*$",
                true,
                "disallowed",
                "blocking this crawler across the site",
            ),
            (
                "Allow: /public$",
                false,
                "allowed",
                "effective Allow exception",
            ),
            (
                "Allow: /*/public$",
                false,
                "disallowed",
                "Allow exceptions could not be verified",
            ),
        ] {
            page.robots_txt = Some(format!("User-agent: *\nDisallow: /**\n{rules}"));
            let report = robots_report(&page);
            let row = &report["crawlerAccess"][0];
            assert_eq!(row["siteWideRestriction"], restricted);
            assert_eq!(row["root"]["directive"]["value"], "/**");
            assert_eq!(row["page"]["state"], page_state);
            assert!(
                row["recommendation"]
                    .as_str()
                    .unwrap()
                    .contains(recommendation)
            );
        }
    }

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
        let access = report["crawlerAccess"].as_array().unwrap();
        let row = |crawler| access.iter().find(|row| row["crawler"] == crawler).unwrap();
        let google = row("Googlebot");
        assert_eq!(google["root"]["directive"]["line"], 4);
        assert_eq!(google["root"]["matchedGroup"], "googlebot");
        assert_eq!(google["siteWideRestriction"], false);
        assert_eq!(row("OAI-SearchBot")["root"]["matchedGroup"], "*");
        assert_eq!(row("OAI-SearchBot")["siteWideRestriction"], true);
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
        let run = |page: &Context| {
            let mut requests = MAX_REQUESTS;
            compare(page, &filter, deadline, 1000, "Sonjoo", &[], &mut requests)
        };
        assert_eq!(run(&page)["state"], "robots-unavailable");
        page.robots_response_status = Some(200);
        page.robots_txt = Some("User-agent: *\nDisallow: /\n".into());
        let report = run(&page);
        assert_eq!(report["state"], "unmeasured");
        assert_eq!(report["browser"]["state"], "robots-disallowed");
        assert_eq!(report["crawlers"].as_array().unwrap().len(), 7);
        let subset = compare(
            &page,
            &filter,
            deadline,
            1000,
            "Sonjoo",
            &[json!("Applebot")],
            &mut MAX_REQUESTS.clone(),
        );
        assert_eq!(subset["crawlers"].as_array().unwrap().len(), 1);
        assert_eq!(subset["crawlers"][0]["crawler"], "Applebot");
        let access = robots_report(&page);
        assert!(
            access["crawlerAccess"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| {
                    row["root"]["matchedGroup"] == "*" && row["siteWideRestriction"] == true
                })
        );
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
        assert_eq!(response_evidence(&response, false).0, "http-error");
        response
            .headers
            .insert("cf-mitigated".into(), "challenge".into());
        assert_eq!(response_evidence(&response, false).0, "challenge-signal");
        response.headers.remove("cf-mitigated");
        response
            .headers
            .insert("content-type".into(), "text/html".into());
        response.status = 200;
        response.html = "<a href='/cdn-cgi/challenge-platform/help'>Documentation</a><script src='/cdn-cgi/challenge-platform/sdk.js'></script>".into();
        assert_eq!(response_evidence(&response, true).0, "response");
        response.html.push_str("<form id='challenge-form'></form>");
        assert_eq!(response_evidence(&response, true).0, "challenge-signal");
        response.status = 206;
        response.html = "<main>Partial text</main>".into();
        assert!(response_evidence(&response, true).1.is_none());
        response.status = 429;
        assert_eq!(response_evidence(&response, false).0, "rate-limited");
    }
    #[test]
    fn malformed_records_keep_agent_groups_open_and_trailing_wildcards_tie() {
        let body = "User-agent: Googlebot\nDisallow: invalid\nUser-agent: bingbot\nAllow: /guide\nDisallow: /guide**\nDisallow: /";
        for product in ["Googlebot", "bingbot"] {
            let policy = RobotsMatcher::for_product(body, product);
            assert_eq!(
                policy.decision("https://example.test/guide/"),
                (true, Some("/guide"))
            );
            assert!(!policy.is_allowed("https://example.test/other"));
        }
    }

    #[test]
    fn equivalent_trailing_wildcards_tie_in_both_matcher_modes() {
        for records in [
            "Allow: /guide\nDisallow: /guide**",
            "Disallow: /guide\nAllow: /guide*",
        ] {
            let robots = format!("User-agent: Googlebot\n{records}");
            for policy in [
                RobotsMatcher::new(&robots, "Googlebot"),
                RobotsMatcher::for_product(&robots, "Googlebot"),
            ] {
                assert!(policy.is_allowed("https://example.test/guide/"));
            }
        }
    }

    #[test]
    fn robots_line_endings_preserve_groups_and_evidence_lines() {
        for ending in ["\n", "\r\n", "\r"] {
            let body = [
                "User-agent: *",
                "Disallow: /",
                "",
                "User-agent: Googlebot",
                "Allow: /",
                "Noindex: /",
                "Sitemap: https://example.test/sitemap.xml",
            ]
            .join(ending);
            let mut page = Context::from_html("https://example.test/", "<main>Home</main>");
            page.robots_response_status = Some(200);
            page.robots_txt = Some(body.clone());
            assert!(!RobotsMatcher::new(&body, "OtherBot").is_allowed(page.url.as_str()));
            let report = robots_report(&page);
            let google = report["crawlerAccess"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["crawler"] == "Googlebot")
                .unwrap();
            assert_eq!(google["page"]["directive"]["line"], 5);
            assert_eq!(google["page"]["state"], "allowed");
            assert_eq!(report["notes"][0]["line"], 6);
            assert_eq!(
                crate::sitemap::parse_sitemap_declarations(&body),
                vec!["https://example.test/sitemap.xml"]
            );
        }
    }

    #[test]
    fn crawler_blocks_ignore_volatile_markup_but_keep_prices() {
        let sample = |html| comparable_text(&scraper::Html::parse_document(html));
        let baseline = sample(
            "<main><h1>Books</h1><p>$12</p><time datetime='x'>Today</time><p>Updated: 2026-04-04 10:30</p></main>",
        );
        let same = sample(
            "<main><h2>Books</h2><p><strong>$12</strong></p><div class=rotating-banner>New</div></main>",
        );
        assert_eq!(baseline.blocks, same.blocks);
        let other = sample("<main><h1>Books</h1><p>Discount keywords</p></main>");
        assert_eq!(changed_blocks(&baseline, &other).1, ["$12"]);
        assert_eq!(changed_blocks(&other, &baseline).1, ["Discount keywords"]);
    }

    #[test]
    fn challenge_needs_evidence_and_a_comparable_visitor() {
        let test = |html| interstitial(&scraper::Html::parse_document(html));
        assert!(test(
            "<main>Verify you are human<div class=g-recaptcha></div></main>"
        ));
        assert!(test(
            "<form>Verify you are human<div class=g-recaptcha></div><textarea name=g-recaptcha-response></textarea></form>"
        ));
        assert!(!test("<main>Verify you are human</main>"));
        assert!(!test(
            "<form>Verify you are human<input type=email><div class=g-recaptcha></div></form>"
        ));
        let challenge = Probe {
            canonical_targets: Default::default(),
            evidence: json!({"state":"challenge-signal"}),
            text: None,
            path: Some(vec![(200, None)]),
        };
        let normal = Probe {
            canonical_targets: Default::default(),
            evidence: json!({"state":"response"}),
            text: Some(PrimaryText::sample(&scraper::Html::parse_document(
                "<main>Service</main>",
            ))),
            path: Some(vec![(200, None)]),
        };
        for (browser, scope) in [
            (&normal, "crawler-only"),
            (&challenge, "shared"),
            (&Probe::skipped(vec![], "deadline"), "inconclusive"),
        ] {
            let mut row = json!({"crawler":"Applebot"});
            compare_evidence(browser, &[], &challenge, &mut row);
            assert_eq!(row["challengeScope"], scope);
            assert!(row["primaryTextDifference"].is_null());
        }
    }

    #[test]
    fn path_comparisons_cover_matching_errors_divergence_and_failures() {
        let sample = |status| Probe {
            canonical_targets: Default::default(),
            path: Some(vec![(status, None)]),
            text: None,
            evidence: json!({}),
        };
        for (start, end, expected) in [
            (200, 200, false),
            (503, 503, false),
            (200, 403, true),
            (200, 429, true),
        ] {
            let mut row = json!({});
            compare_evidence(&sample(start), &[], &sample(end), &mut row);
            assert_eq!(row["differentHttpPath"], expected);
        }
        let mut row = json!({});
        compare_evidence(
            &sample(200),
            &[],
            &Probe::skipped(vec![], "response-unavailable"),
            &mut row,
        );
        assert!(row["differentHttpPath"].is_null());
    }

    #[test]
    fn complete_empty_samples_still_support_block_deltas() {
        let probe = |html| Probe {
            canonical_targets: Default::default(),
            evidence: json!({}),
            path: Some(vec![(200, None)]),
            text: Some(PrimaryText::sample(&scraper::Html::parse_document(html))),
        };
        let empty = probe("<main></main>");
        let text = probe("<main><p>Pickup instructions</p></main>");
        for (before, after, added, removed) in [
            (&empty, &text, 1, 0),
            (&text, &empty, 0, 1),
            (&empty, &empty, 0, 0),
        ] {
            let mut row = json!({});
            compare_evidence(before, &[], after, &mut row);
            assert_eq!(row["primaryTextChanges"]["addedBlocks"], added);
            assert_eq!(row["primaryTextChanges"]["removedBlocks"], removed);
            assert_eq!(row["primaryTextDifference"], added + removed > 0);
            assert!(row["primaryTextSimilarity"].is_null());
        }
    }

    #[test]
    fn undocumented_exact_headers_use_labeled_product_tokens() {
        let mut page = Context::from_html("https://example.test/", "<main>Home</main>");
        page.robots_response_status = Some(200);
        page.robots_txt = Some("User-agent: *\nDisallow: /".into());
        let mut budget = MAX_REQUESTS;
        let report = compare(
            &page,
            &UrlFilter::new(Default::default()).unwrap(),
            Instant::now() + Duration::from_secs(1),
            1000,
            "Sonjoo",
            &[],
            &mut budget,
        );
        let rows = report["crawlers"].as_array().unwrap();
        for crawler in ["bingbot", "ClaudeBot"] {
            let row = rows.iter().find(|row| row["crawler"] == crawler).unwrap();
            assert_eq!(row["userAgent"], crawler);
            assert_eq!(row["userAgentMode"], "product-token-simulation");
        }
        let google = rows
            .iter()
            .find(|row| row["crawler"] == "Googlebot")
            .unwrap();
        assert_eq!(google["userAgentMode"], "documented-header-simulation");
    }

    #[test]
    fn complete_paths_use_unredacted_destinations_and_content_uses_primary_blocks() {
        let destination =
            |query| Url::parse(&format!("https://example.test/page?key={query}")).unwrap();
        let probe = |url: Url, html: &str| Probe {
            canonical_targets: Default::default(),
            evidence: json!({"location":evidence_url(&url)}),
            path: Some(vec![(302, Some(url)), (200, None)]),
            text: Some(PrimaryText::sample(&scraper::Html::parse_document(html))),
        };
        let mut baseline = probe(
            destination("first"),
            "<main><p>Shared heading</p><p>Old delivery terms</p></main>",
        );
        let mut observed = probe(
            destination("second"),
            "<main><p>Shared heading</p><p>New pickup instructions</p></main>",
        );
        let mut row = json!({});
        assert_eq!(baseline.evidence, observed.evidence);
        compare_evidence(&baseline, &[], &observed, &mut row);
        assert_eq!(row["differentHttpPath"], true);
        assert_eq!(row["contentState"], "redirect");
        assert!(row["primaryTextChanges"].is_null());
        baseline.path = Some(vec![(200, None)]);
        observed.path = baseline.path.clone();
        compare_evidence(&baseline, &[], &observed, &mut row);
        assert_eq!(
            row["primaryTextChanges"]["removedExamples"],
            json!(["Old delivery terms"])
        );
        assert_eq!(
            row["primaryTextChanges"]["addedExamples"],
            json!(["New pickup instructions"])
        );
        observed.path = None;
        observed.text.as_mut().unwrap().complete = false;
        let mut unresolved = json!({});
        compare_evidence(&baseline, &[], &observed, &mut unresolved);
        assert!(unresolved["differentHttpPath"].is_null());
        assert!(unresolved["primaryTextDifference"].is_null());
    }
}
