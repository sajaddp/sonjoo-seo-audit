use super::*;

pub(super) fn technical(c: &Context, o: &mut Vec<Value>) {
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
    if (400..600).contains(&s) && c.peer_count() > 0 {
        let rule = if s < 500 {
            "technical-4xx-non-404"
        } else {
            "technical-server-error"
        };
        if let Some(row) = o.iter_mut().find(|r| r["ruleId"] == rule) {
            let sources = crawl_checks::crawl_links(c).referring_pages(url);
            row["details"]["referringPageSample"] = json!(sources);
        }
    }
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
    ("ar", "الصفحة غير موجودة", "الصفحة المطلوبة غير موجودة"),
    (
        "ar",
        "لم يتم العثور على الصفحة",
        "لم نتمكن من العثور على الصفحة المطلوبة",
    ),
    ("he", "הדף לא נמצא", "הדף המבוקש לא נמצא"),
    ("he", "העמוד לא נמצא", "העמוד שחיפשת אינו קיים"),
    (
        "de",
        "seite nicht gefunden",
        "die angeforderte seite wurde nicht gefunden",
    ),
    (
        "de",
        "seite nicht verfügbar",
        "die gesuchte seite existiert nicht",
    ),
    ("fr", "page introuvable", "la page demandée est introuvable"),
    (
        "fr",
        "page non trouvée",
        "la page que vous recherchez est introuvable",
    ),
    (
        "es",
        "página no encontrada",
        "no se ha encontrado la página solicitada",
    ),
    (
        "es",
        "página no disponible",
        "la página que buscas no existe",
    ),
    (
        "pt",
        "página não encontrada",
        "a página solicitada não foi encontrada",
    ),
    (
        "pt",
        "página não localizada",
        "a página que você procura não existe",
    ),
    (
        "ru",
        "страница не найдена",
        "запрошенная страница не найдена",
    ),
    (
        "ru",
        "страница не существует",
        "к сожалению, такой страницы нет",
    ),
    ("tr", "sayfa bulunamadı", "aradığınız sayfa bulunamadı"),
    ("tr", "sayfa mevcut değil", "aradığınız sayfa mevcut değil"),
    ("zh", "页面未找到", "您请求的页面不存在"),
    ("zh", "找不到页面", "您访问的页面不存在"),
    (
        "ja",
        "ページが見つかりません",
        "お探しのページが見つかりません",
    ),
    (
        "ja",
        "ページが見つかりませんでした",
        "お探しのページは見つかりませんでした",
    ),
];

pub(super) fn soft404(c: &Context, o: &mut Vec<Value>) {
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
    let mut supports_language = matches!(primary_language, Some("en" | "fa"))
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
            r"(?:page|url|resource|product|article)(?: you(?: requested| are looking for| were looking for|'re looking for))? ",
            r"(?:was not found|could not be found|cannot be found|doesn't exist|does not exist|",
            r"is no longer available|has been removed|has been deleted)|",
            r"(?:we )?(?:couldn't|could not|can't|cannot) find (?:the|this|that) ",
            r"(?:page|url|resource)(?: you(?: requested| are looking for| were looking for|'re looking for))?|",
            r"(?:page )?not found)",
            r"(?:[.!?,;…]|$)"
        ))
        .expect("valid missing-page expression")
    });
    let opening_signal = |opening: &str| {
        // A status prefix introduces prose. It never corroborates a heading on its own.
        let opening = re(r"^(?:error )?404(?: error)?[ :：–—-]+").replace(opening, "");
        let opening = re(r"^عذرا[،,!.]? *").replace(&opening, "");
        MISSING_PAGE
            .find(&opening)
            .map(|hit| hit.as_str().to_owned())
            .or_else(|| soft404_persian(&opening, false))
            .or_else(|| {
                SOFT_404_PHRASES.iter().find_map(|(_, heading, body)| {
                    [*body, *heading]
                        .into_iter()
                        .find(|phrase| {
                            opening.strip_prefix(*phrase).is_some_and(|rest| {
                                rest.is_empty()
                                    || rest.starts_with([
                                        '.', '!', '?', '…', '،', '؟', '。', '！', '？',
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
                .filter(|phrase| phrase.chars().any(char::is_alphabetic))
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

    // Repeating an error label in the title and H1 is not independent evidence.
    let heading_signal = title_signal.is_some() || h1_signal.is_some();
    let confirmed = body_signal.is_some() && heading_signal;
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
        &text
            .chars()
            .take(10_000)
            .filter(|c| !matches!(c, '\u{064b}'..='\u{0652}' | '\u{200e}' | '\u{200f}'))
            .map(|c| match c {
                '۴' | '٤' => '4',
                '۰' | '٠' => '0',
                'ک' => 'ك',
                _ => c,
            })
            .collect::<String>(),
    ))
    .replace(['\u{2018}', '\u{2019}', '\u{02bc}'], "'")
    .trim_end_matches([
        ' ', '.', '!', '?', '\u{2026}', ':', ';', ',', '؟', '。', '！', '？',
    ])
    .to_owned()
}

fn soft404_persian(text: &str, heading: bool) -> Option<String> {
    if !text.starts_with("صفحه") {
        return None;
    }
    let spaced = text.replace('\u{200c}', " ");
    let text = crate::context::normalize_whitespace(&spaced);
    let hit = re(r"^صفحه(?:ٔ| ?[یي])? (?:مورد ?نظر(?: شما)? |درخواست[یي](?: شما)? )?(?:[یي]افت نشد|پ[یي]دا نشد|وجود ندارد)")
        .find(&text)?;
    let rest = &text[hit.end()..];
    (rest.is_empty() || !heading && rest.starts_with(['.', '!', '؟', '،', '…']))
        .then(|| hit.as_str().to_owned())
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
                    "we can't find that page",
                    "we couldn't find that page",
                    "not found",
                    "error 404",
                    "404 error",
                    "404 not found",
                    "404 page not found",
                    "this page could not be found",
                    "oops! that page can't be found",
                ]
                .contains(&segment.as_str())
                    || soft404_persian(segment, true).is_some()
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
pub(super) fn robots_file_valid(url: &str, content: &str) -> Value {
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
            "content-usage" | "crawl-delay" | "host" | "clean-param" | "request-rate"
            | "visit-time" | "noindex" => {}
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

#[path = "amp.rs"]
mod amp;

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
                {
                    let mut details = json!({"ampUrl":url.as_str()});
                    if let Some(result) = amp::observe(url.as_str(), 0, "") {
                        details["officialValidator"] = result;
                    }
                    details
                },
                "could-not-verify",
            );
        }
    };
    let validation = amp::observe(fetched.url.as_str(), fetched.status, &fetched.html);
    let mut response = json!({"ampUrl":url.as_str(),"status":fetched.status});
    if let Some(value) = &validation {
        response["officialValidator"] = value.clone();
    }
    if probe_unavailable(fetched.status) {
        return not_measured(
            ID,
            format!("The AMP page temporarily returned HTTP {}", fetched.status),
            response,
            "could-not-verify",
        );
    }
    if !(200..300).contains(&fetched.status) {
        return fail(
            ID,
            format!("The AMP page {url} does not load (HTTP {})", fetched.status),
            response,
        );
    }
    let Ok(_lease) = c.admit_probe(&fetched) else {
        return not_measured(
            ID,
            "AMP parser memory exhausted",
            response,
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
    if let Some(value) = validation {
        details["officialValidator"] = value;
    }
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
        let Some(result) = missing_page_probe(c) else {
            return;
        };
        o.push(result);
    }
    if c.rule_enabled("technical-amp-pairing") {
        let mut pairing = amp_pairing(c);
        if (c.document.root_element().attr("amp").is_some()
            || c.document.root_element().attr("⚡").is_some())
            && let Some(validation) = amp::observe(c.document_url().as_str(), c.status, &c.html)
        {
            pairing["details"]["observedAmpValidator"] = validation;
        }
        o.push(pairing);
    }
}

fn missing_page_probe(c: &Context) -> Option<Value> {
    // This random path tests the origin's error page, independent of the crawled path.
    let base = c.url.origin().ascii_serialization();
    let key = format!("technical-404-page:{base}");
    let share = c.crawl_links.is_some()
        && !c.private_response()
        && !c.fetcher.cancelled()
        && c.fetcher.network_evidence().is_none();
    let cache = || {
        c.site_analysis_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    };
    if share && let Some(row) = cache().get(&key) {
        return Some(row.clone());
    }
    let test_url = format!(
        "{base}/seo-audit-test-nonexistent-page-{:016x}",
        rand::random::<u64>()
    );
    let response = technical_probe(c, &test_url);
    let reusable = share
        && response.as_ref().is_ok_and(|page| {
            page.status == 404
                && page.redirect_chain.len() <= 1
                && page.header("vary").is_none()
                && !crate::captures::private_response(&page.headers)
        });
    let result = match response {
        Err(error) => not_measured(
            "technical-404-page",
            format!("Failed to test 404 page: {error}"),
            json!({"testUrl":test_url,"error":error.to_string()}),
            "could-not-verify",
        ),
        Ok(r) => {
            let s = r
                .redirect_chain
                .first()
                .and_then(|p| p["statusCode"].as_u64())
                .unwrap_or(r.status as u64);
            if matches!(s, 401 | 403) || u16::try_from(s).is_ok_and(probe_unavailable) {
                not_measured(
                    "technical-404-page",
                    format!("Could not verify the not-found response (HTTP {s})"),
                    json!({"testUrl":test_url,"statusCode":s}),
                    "could-not-verify",
                )
            } else if s == 200 {
                fail(
                    "technical-404-page",
                    "Non-existent page returned 200 instead of 404 (soft 404 issue)",
                    json!({"testUrl":test_url,"statusCode":s,"issue":"Soft 404 - returns 200 for non-existent pages"}),
                )
            } else if (300..400).contains(&s) {
                warn(
                    "technical-404-page",
                    format!("Non-existent page redirects ({s}) instead of returning 404"),
                    json!({"testUrl":test_url,"statusCode":s,"issue":"Redirect on 404 - may cause crawl issues"}),
                )
            } else if s != 404 {
                warn(
                    "technical-404-page",
                    format!("Non-existent page returned {s} instead of 404"),
                    json!({"testUrl":test_url,"statusCode":s}),
                )
            } else {
                let _lease = c.admit_probe(&r).ok()?;
                let lower = r.html.to_lowercase();
                let navigation = re(r#"(?i)<(nav|header|footer)[\s>]|class=["'][^"']*(nav|menu)"#)
                    .is_match(&r.html);
                let error_document = scraper::Html::parse_document(&r.html);
                let english = crate::context::english_document(&error_document);
                let known_server_text =
                    lower.contains("the requested url was not found on this server");
                if !english && !known_server_text {
                    let details =
                        json!({"testUrl":test_url,"statusCode":s,"hasNavigation":navigation});
                    if navigation {
                        pass(
                            "technical-404-page",
                            "The observed HTTP 404 response provides navigation",
                            details,
                        )
                    } else {
                        not_measured(
                            "technical-404-page",
                            "HTTP 404 is correct; localized error-page content could not be assessed",
                            details,
                            "could-not-verify",
                        )
                    }
                } else {
                    let substantial = jslen(
                        re(r"\s+")
                            .replace_all(&re("<[^>]*>").replace_all(&r.html, " "), " ")
                            .trim(),
                    ) > 500;
                    let helpful = [
                        "nav",
                        "menu",
                        "header",
                        "footer",
                        "search",
                        "home",
                        "homepage",
                        "go back",
                        "return",
                        "sorry",
                        "oops",
                        "looking for",
                        "help",
                        "contact",
                    ]
                    .iter()
                    .filter(|s| lower.contains(**s))
                    .count();
                    let default = [
                        "apache",
                        "not found",
                        "the requested url",
                        "was not found on this server",
                        "nginx",
                        "internet information services",
                        "iis",
                        "error 404",
                        "404 error",
                        "404 not found",
                        "page not found",
                        "file not found",
                        "not found",
                    ]
                    .iter()
                    .any(|s| lower.contains(s));
                    let custom = (navigation || substantial || helpful >= 3)
                        && !(default && !navigation && !substantial);
                    let mut indicators = Vec::new();
                    let mut issues: Vec<String> = Vec::new();
                    if navigation {
                        indicators.push("Has navigation elements".into());
                    } else {
                        issues.push("Missing navigation elements".into());
                    }
                    if substantial {
                        indicators.push("Has substantial content".into());
                    } else {
                        issues.push("Limited content on error page".into());
                    }
                    if helpful >= 3 {
                        indicators.push(format!("Has {helpful} helpful content indicators"));
                    }
                    if re(r"(?i)<title[^>]*>[^<]+</title>").is_match(&r.html) {
                        indicators.push("Has title tag".into());
                    }
                    if default && !navigation && !substantial {
                        issues.push("Appears to be a default server error page".into());
                    }
                    if helpful < 2 {
                        issues.push(
                            "Missing helpful content (search, suggestions, contact info)".into(),
                        );
                    }
                    let d = json!({"testUrl":test_url,"statusCode":s,"isCustom":custom,"hasNavigation":navigation,"hasHelpfulContent":helpful>=2,"indicators":indicators,"issues":issues});
                    if custom {
                        pass(
                            "technical-404-page",
                            "Site has a custom 404 page with proper navigation and content",
                            d,
                        )
                    } else if navigation || helpful >= 2 {
                        warn(
                            "technical-404-page",
                            "404 page exists but could be improved",
                            d,
                        )
                    } else {
                        fail(
                            "technical-404-page",
                            "404 page appears to be a default server error page",
                            d,
                        )
                    }
                }
            }
        }
    };
    if reusable {
        let mut cache = cache();
        if cache.len() < 64 {
            cache.insert(key, result.clone());
        }
    }
    Some(result)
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
