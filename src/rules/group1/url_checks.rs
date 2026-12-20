use super::*;

pub(in crate::rules) fn percent_decode(s: &str) -> Option<String> {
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
pub(super) fn uppercase_path_letters(path: &str) -> Vec<String> {
    re(r"%[[:xdigit:]]{2}|[A-Z]")
        .find_iter(path)
        .filter(|m| m.len() == 1)
        .map(|m| m.as_str().to_string())
        .collect()
}
pub(super) fn url_rules(c: &Context, o: &mut Vec<Value>) {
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
