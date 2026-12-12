use crate::context::{validate_url, BodyLimitExceeded, Context, RequestOptions};
use crate::engine::robots_allowed;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

use std::time::{Duration, Instant};
use url::Url;

use super::{not_measured, pass, warn};

pub(crate) const ID: &str = "security-security-txt";
const PATH: &str = "/.well-known/security.txt";
const MAX_BYTES: usize = 32 * 1024;
const MAX_FIELD_EXAMPLES: usize = 100;
const MAX_REDIRECTS: usize = 5;

pub(crate) fn observe(
    context: &Context,
    source: &Url,
    config: &Value,
    opts: &crate::engine::AuditOptions,
    seen: &mut crate::resource::Distinct,
) -> anyhow::Result<Value> {
    let target = source
        .join(PATH)
        .expect("a document URL has an HTTP origin");
    let details = json!({"url": target.as_str(), "origin": source.origin().ascii_serialization()});
    if source.scheme() != "https" {
        return Ok(unavailable(
            "HTTPS origin was not observed",
            details,
            "not-applicable",
        ));
    }
    if !context.collect_tls || config["_runtime"]["storedAnalysis"] == true {
        return Ok(unavailable(
            "No live origin measurement is available",
            details,
            "could-not-verify",
        ));
    }
    let respect_robots = !opts.staging
        && config["crawler"]["respect_robots"]
            .as_bool()
            .unwrap_or(true);
    let user_agent = config["crawler"]["user_agent"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(crate::AUDIT_USER_AGENT);
    let robots = context.robots_txt.as_deref();
    let robots_known =
        robots.is_some() || matches!(context.robots_response_status, Some(404 | 410));
    if respect_robots && !robots_known {
        return Ok(unavailable(
            "The origin's robots.txt policy could not be verified",
            details,
            "could-not-verify",
        ));
    }
    if !seen.insert(0, 0, None, &source.origin().ascii_serialization())? {
        return Ok(unavailable(
            "security.txt is recorded once for this origin",
            details,
            "not-applicable",
        ));
    }
    Ok(fetch(
        context,
        target,
        details,
        opts,
        source,
        user_agent,
        respect_robots,
    ))
}

fn fetch(
    context: &Context,
    mut target: Url,
    mut details: Value,
    opts: &crate::engine::AuditOptions,
    source: &Url,
    user_agent: &str,
    respect_robots: bool,
) -> Value {
    let crawler_filter = if opts.crawl
        && (!context.url_filter_options.include.is_empty()
            || !context.url_filter_options.exclude.is_empty())
    {
        match crate::url_filter::UrlFilter::new(context.url_filter_options.clone()) {
            Ok(filter) => Some(filter),
            Err(_) => {
                return unavailable(
                    "The crawl scope could not be verified",
                    details,
                    "could-not-verify",
                )
            }
        }
    } else {
        None
    };
    let timeout = context.fetcher.timeout_ms.min(10_000);
    let options = RequestOptions {
        follow_redirects: false,
        retry_rate_limits: false,
        memoize: false,
        max_bytes: MAX_BYTES,
        timeout_ms: Some(timeout),
        abandon_deadline: Some(Instant::now() + Duration::from_millis(timeout)),
        private_origin: Some(source.clone()),
        ..Default::default()
    };
    let mut chain = Vec::new();
    for redirects in 0..=MAX_REDIRECTS {
        details["currentUrl"] = json!(target.as_str());
        if crawler_filter
            .as_ref()
            .is_some_and(|filter| !filter.should_crawl(target.as_str()))
            || !context.fetcher.crawl_navigation_allowed(target.as_str())
        {
            details["redirectChain"] = json!(chain);
            return unavailable(
                "security.txt retrieval is outside the crawl scope",
                details,
                "not-applicable",
            );
        }
        if respect_robots
            && context
                .robots_txt
                .as_deref()
                .is_some_and(|text| !robots_allowed(text, &target, user_agent))
        {
            details["redirectChain"] = json!(chain);
            details["state"] = json!("robots-disallowed");
            return not_measured(
                ID,
                "security.txt retrieval is disallowed by robots.txt",
                details,
                "could-not-verify",
            );
        }
        let response = match context.fetcher.request(target.as_str(), options.clone()) {
            Ok(response) => response,
            Err(error) => {
                details["redirectChain"] = json!(chain);
                details["error"] = json!(error.to_string());
                details["state"] = json!(if BodyLimitExceeded::from_error(&error).is_some() {
                    "response-too-large"
                } else {
                    "unavailable"
                });
                return not_measured(
                    ID,
                    "Could not retrieve security.txt",
                    details,
                    "could-not-verify",
                );
            }
        };
        let location = response.header("location");
        chain.push(
            json!({"url": target.as_str(), "statusCode": response.status, "location": location}),
        );
        details["statusCode"] = json!(response.status);
        details["contentType"] = json!(response.header("content-type"));
        if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            details["redirectChain"] = json!(chain);
            return match response.status {
                404 | 410 => {
                    details["state"] = json!("missing");
                    warn(
                        ID,
                        "No security.txt was found at the well-known location",
                        details,
                    )
                }
                200 => validate_body(
                    details,
                    &target,
                    response.header("content-type"),
                    &response.bytes,
                    context
                        .now
                        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis()),
                ),
                _ => {
                    details["state"] = json!("inaccessible");
                    not_measured(
                        ID,
                        "The security.txt resource is inaccessible",
                        details,
                        "could-not-verify",
                    )
                }
            };
        }
        let Some(mut next) = location
            .and_then(|location| target.join(location).ok())
            .and_then(|next| validate_url(next.as_str()).ok())
        else {
            details["redirectChain"] = json!(chain);
            details["state"] = json!("invalid-redirect");
            return warn(
                ID,
                "The security.txt redirect has no valid destination",
                details,
            );
        };
        next.set_fragment(None);
        if next.scheme() != "https" {
            details["redirectChain"] = json!(chain);
            details["state"] = json!("insecure-redirect");
            return warn(
                ID,
                "The security.txt redirect does not preserve HTTPS",
                details,
            );
        }
        if next.origin() != source.origin() {
            details["redirectChain"] = json!(chain);
            return unavailable(
                "The security.txt redirect leaves the audited origin",
                details,
                "could-not-verify",
            );
        }
        if redirects == MAX_REDIRECTS || chain.iter().any(|hop| hop["url"] == next.as_str()) {
            details["redirectChain"] = json!(chain);
            details["state"] = json!("redirect-incomplete");
            return not_measured(
                ID,
                "The security.txt redirect chain did not complete",
                details,
                "could-not-verify",
            );
        }
        target = next;
    }
    unreachable!("all bounded redirect outcomes return")
}

fn unavailable(message: &str, mut details: Value, reason: &str) -> Value {
    details["state"] = json!("unmeasured");
    not_measured(ID, message, details, reason)
}

fn content_type_valid(header: Option<&str>) -> bool {
    let Some(header) = header else { return false };
    let (mut quoted, mut escaped) = (false, false);
    let mut parts = header.split(|character| {
        if escaped {
            escaped = false;
        } else if character == '"' {
            quoted = !quoted;
        } else if character == '\\' && quoted {
            escaped = true;
        } else if character == ';' && !quoted {
            return true;
        }
        false
    });
    if !parts
        .next()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("text/plain"))
    {
        return false;
    }
    let mut charsets = parts.filter_map(|part| {
        let (key, value) = part.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim())
    });
    charsets.next().is_some_and(|value| {
        value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .unwrap_or(value)
            .eq_ignore_ascii_case("utf-8")
    }) && charsets.next().is_none()
}

fn uri(value: &str) -> Option<Url> {
    if !super::compiled_regex(r"^(?:[A-Za-z0-9._~:/?#\[\]@!$&'()*+,;=-]|%[0-9A-Fa-f]{2})+$")
        .is_match(value)
    {
        return None;
    }
    let parsed = Url::parse(value).ok()?;
    match parsed.scheme() {
        "http" => None,
        "https"
            if !value
                .get(..8)
                .is_some_and(|v| v.eq_ignore_ascii_case("https://"))
                || parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some() =>
        {
            None
        }
        "mailto"
            if !parsed.path().split(',').all(|address| {
                address.rsplit_once('@').is_some_and(|(local, domain)| {
                    !local.is_empty() && !local.contains('@') && !domain.is_empty()
                })
            }) =>
        {
            None
        }
        _ => Some(parsed),
    }
}

fn uri_syntax(value: &str, parsed: Option<&Url>) -> Option<bool> {
    match parsed.map(Url::scheme) {
        Some("tel") => telephone(value.split_once(':')?.1),
        Some(_) => Some(true),
        None => Some(false),
    }
}

// None denotes syntactically plausible parameters whose semantics are unverified.
fn telephone(value: &str) -> Option<bool> {
    // RFC 3966 treats escaped unreserved characters as equivalent. Leave
    // delimiters encoded so they cannot change the URI's structure.
    let value = if value.contains('%') {
        super::compiled_regex(r"%([0-9A-Fa-f]{2})").replace_all(
            value,
            |escape: &regex::Captures<'_>| {
                let byte = u8::from_str_radix(&escape[1], 16).expect("two hex digits");
                if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
                    char::from(byte).to_string()
                } else {
                    escape[0].to_owned()
                }
            },
        )
    } else {
        std::borrow::Cow::Borrowed(value)
    };
    let global_number = super::compiled_regex(r"^\+[0-9().-]*[0-9][0-9().-]*$");
    let local_number = super::compiled_regex(r"(?i)^[0-9a-f*#().-]*[0-9a-f*#][0-9a-f*#().-]*$");
    let mut parts = value.split(';');
    let number = parts.next()?;
    let global = number.starts_with('+');
    let number_pattern = if global {
        &global_number
    } else {
        &local_number
    };
    if !number_pattern.is_match(number) {
        return Some(false);
    }

    let mut context = false;
    let mut previous = None::<&str>;
    let mut unsupported = false;
    for (index, part) in parts.enumerate() {
        let (name, value) = part
            .split_once('=')
            .map_or((part, None), |(n, v)| (n, Some(v)));
        let valid = if name.eq_ignore_ascii_case("ext") {
            index == 0 && value.is_some_and(|v| super::compiled_regex(r"^[0-9().-]+$").is_match(v))
        } else if name.eq_ignore_ascii_case("isub") {
            unsupported = true;
            index == 0
                && value.is_some_and(|v| {
                    super::compiled_regex(r"^(?:[A-Za-z0-9/?:@&=+$,_.!~*'()-]|%[0-9A-Fa-f]{2})+$")
                        .is_match(v)
                })
        } else if name.eq_ignore_ascii_case("phone-context") {
            let valid = !global && !context && previous.is_none() && value.is_some_and(|v| {
                global_number.is_match(v)
                    || super::compiled_regex(
                        r"(?i)^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)*[a-z](?:[a-z0-9-]*[a-z0-9])?\.?$",
                    )
                    .is_match(v)
            });
            context = true;
            valid
        } else {
            let lower = |byte: u8| byte.to_ascii_lowercase();
            let ordered = previous
                .is_none_or(|last| last.bytes().map(lower).cmp(name.bytes().map(lower)).is_lt());
            previous = Some(name);
            unsupported |= name
                .get(..2)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("m-"));
            ordered
                && !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && value.is_none_or(|v| {
                    super::compiled_regex(r"^(?:[A-Za-z0-9\[\]/:&+$_.!~*'()-]|%[0-9A-Fa-f]{2})+$")
                        .is_match(v)
                })
        };
        if !valid {
            return Some(false);
        }
    }
    if !global && !context {
        Some(false)
    } else {
        (!unsupported).then_some(true)
    }
}

fn signed_body(text: &str) -> Option<(&str, bool)> {
    const BEGIN: &str = "-----BEGIN PGP SIGNED MESSAGE-----";
    const SIGNATURE: &str = "-----BEGIN PGP SIGNATURE-----";
    const END: &str = "-----END PGP SIGNATURE-----";
    if !text.starts_with(BEGIN) {
        return Some((text, false));
    }
    let rest = text.strip_prefix(BEGIN)?;
    let rest = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))?;
    let (headers, rest) = split_armor_headers(rest)?;
    if headers.is_empty()
        || !headers.lines().all(|line| {
            line.strip_prefix("Hash: ").is_some_and(|value| {
                value.split(',').all(|hash| {
                    !hash.is_empty()
                        && hash
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                })
            })
        })
    {
        return None;
    }
    let (body, signature) = rest.split_once(SIGNATURE)?;
    let signature = signature
        .strip_prefix("\r\n")
        .or_else(|| signature.strip_prefix('\n'))?;
    let (_, payload) = split_armor_headers(signature)?;
    let payload = payload.trim_end_matches(['\r', '\n']).strip_suffix(END)?;
    if !body.ends_with('\n')
        || !payload.ends_with('\n')
        || !payload.lines().all(|line| {
            !line.is_empty()
                && line
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'=' | b'+' | b'/'))
        })
    {
        return None;
    }
    Some((body, true))
}

fn split_armor_headers(text: &str) -> Option<(&str, &str)> {
    let mut consumed = 0;
    for line in text.split_inclusive('\n') {
        let next = consumed + line.len();
        if matches!(line, "\n" | "\r\n") {
            return Some((&text[..consumed], &text[next..]));
        }
        consumed = next;
    }
    None
}

fn validate_body(
    mut details: Value,
    retrieved: &Url,
    content_type: Option<&str>,
    bytes: &[u8],
    now: i64,
) -> Value {
    let mut issues = Vec::new();
    if !content_type_valid(content_type) {
        issues.push("expected text/plain with charset=utf-8");
    }
    details["bytes"] = json!(bytes.len());
    let Ok(text) = std::str::from_utf8(bytes) else {
        details["bodyBase64"] = json!(STANDARD.encode(bytes));
        issues.push("the body is not UTF-8");
        details["state"] = json!("malformed");
        details["issues"] = json!(issues);
        return warn(ID, "The security.txt response is malformed", details);
    };
    details["body"] = json!(text);
    let Some((body, signed)) = signed_body(text) else {
        details["state"] = json!("malformed");
        details["issues"] = json!(["invalid OpenPGP cleartext envelope"]);
        return warn(
            ID,
            "The security.txt signature envelope is malformed",
            details,
        );
    };
    if signed {
        details["signatureVerification"] = json!("not-performed");
    }
    if !text.ends_with('\n')
        || text.starts_with('\u{feff}')
        || text
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
        || !icu_normalizer::ComposingNormalizerBorrowed::new_nfc().is_normalized(text)
    {
        issues.push("expected Net-Unicode UTF-8 and a final line break");
    }

    let mut fields = Vec::new();
    let mut contacts = 0;
    let mut expires = 0;
    let mut expired = false;
    let mut languages = 0;
    let mut canonical = false;
    let mut canonical_matches = false;
    let mut invalid_lines = Vec::new();
    let mut invalid_count = 0;
    let mut unverified_count = 0;
    let mut field_count = 0;
    for (index, line) in body.lines().enumerate() {
        let line = if signed {
            line.strip_prefix("- ").unwrap_or(line)
        } else {
            line
        };
        let line = line.trim_end_matches([' ', '\t']);
        if line.contains('\r') {
            invalid_count += 1;
            if invalid_lines.len() < MAX_FIELD_EXAMPLES {
                invalid_lines.push(index + 1);
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once(": ").filter(|(name, value)| {
            !name.is_empty()
                && !value.is_empty()
                && name.bytes().all(|byte| matches!(byte, 33..=57 | 59..=126))
        }) else {
            invalid_count += 1;
            if invalid_lines.len() < MAX_FIELD_EXAMPLES {
                invalid_lines.push(index + 1);
            }
            continue;
        };
        let valid =
            match name.to_ascii_lowercase().as_str() {
                "contact" => {
                    contacts += 1;
                    uri_syntax(value, uri(value).as_ref())
                }
                "expires" => {
                    expires += 1;
                    let date = super::compiled_regex(
                    r"^\d{4}-\d{2}-\d{2}[Tt]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:[Zz]|[+-]\d{2}:\d{2})$",
                )
                .is_match(value)
                .then(|| chrono::DateTime::parse_from_rfc3339(value).ok())
                .flatten();
                    if let Some(date) = date {
                        expired |= date.timestamp_millis() <= now;
                    }
                    Some(date.is_some())
                }
                "canonical" => {
                    canonical = true;
                    let url = uri(value);
                    canonical_matches |= url.as_ref() == Some(retrieved);
                    uri_syntax(value, url.as_ref())
                }
                "preferred-languages" => {
                    languages += 1;
                    Some(value.split(',').all(|tag| {
                        super::group4::language_tag(tag.trim_matches([' ', '\t']), false)
                    }))
                }
                "acknowledgments" | "encryption" | "hiring" | "policy" => {
                    uri_syntax(value, uri(value).as_ref())
                }
                _ => Some(true),
            };
        field_count += 1;
        if fields.len() < MAX_FIELD_EXAMPLES {
            fields.push(
                json!({"name": name, "value": value, "line": index + 1, "syntaxValid": valid}),
            );
        }
        if valid == Some(false) {
            invalid_count += 1;
            if invalid_lines.len() < MAX_FIELD_EXAMPLES {
                invalid_lines.push(index + 1);
            }
        }
        unverified_count += usize::from(valid.is_none());
    }
    details["fields"] = json!(fields);
    details["fieldCount"] = json!(field_count);
    if unverified_count > 0 {
        details["unverifiedFieldCount"] = json!(unverified_count);
    }
    if contacts == 0 {
        issues.push("at least one Contact field is required");
    }
    if expires != 1 {
        issues.push("exactly one Expires field is required");
    }
    if languages > 1 {
        issues.push("Preferred-Languages may appear only once");
    }
    if invalid_count != 0 {
        issues.push("one or more field lines are malformed");
        details["invalidLineCount"] = json!(invalid_count);
        details["invalidLines"] = json!(invalid_lines);
    }
    if canonical {
        details["canonicalMatches"] = json!(canonical_matches);
    }
    details["expired"] = json!(expired);
    details["issues"] = json!(issues);
    if !issues.is_empty() {
        details["state"] = json!("malformed");
        warn(ID, "The security.txt response is malformed", details)
    } else if expired {
        details["state"] = json!("expired");
        warn(
            ID,
            "The security.txt disclosure information has expired",
            details,
        )
    } else if canonical && !canonical_matches {
        details["state"] = json!("canonical-mismatch");
        warn(
            ID,
            "The retrieved security.txt URL is absent from its Canonical fields",
            details,
        )
    } else if unverified_count > 0 {
        unavailable(
            "One or more security.txt fields use unverified telephone URI parameters",
            details,
            "could-not-verify",
        )
    } else {
        details["state"] = json!("valid");
        pass(
            ID,
            "The security.txt response meets the checked RFC 9116 requirements",
            details,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(text: &[u8]) -> Value {
        validate_body(
            json!({}),
            &Url::parse("https://example.test/.well-known/security.txt").unwrap(),
            Some("text/plain; charset=UTF-8"),
            text,
            1_767_225_600_000, // 2026-01-01T00:00:00Z
        )
    }

    #[test]
    fn preserves_bytes_when_utf8_decoding_fails() {
        let row = validate(b"Contact: mailto:team@example.test\n# \xff\n");
        assert_eq!(row["details"]["state"], "malformed");
        assert_eq!(
            row["details"]["bodyBase64"],
            STANDARD.encode(b"Contact: mailto:team@example.test\n# \xff\n")
        );
    }

    #[test]
    fn checks_expiration_at_the_exact_observation_time() {
        let row =
            validate(b"contact: mailto:team@example.test\r\nEXPIRES: 2026-01-01t00:00:00z\r\n");
        assert_eq!(row["details"]["state"], "expired");
        assert_eq!(row["details"]["fields"][0]["syntaxValid"], true);
    }

    #[test]
    fn checks_uri_fields_and_retrieved_canonical_without_visiting_them() {
        let row = validate(
            concat!(
                "Contact: mailto:not-an-address\nContact: tel:garbage\n",
                "Contact: tel:+1-201-555-0123\nExpires: 2090-02-31T00:00:00Z\n",
                "Preferred-Languages: en_US\n",
            )
            .as_bytes(),
        );
        assert_eq!(row["details"]["invalidLines"], json!([1, 2, 4, 5]));
        let row = validate(
            concat!(
                "Contact: mailto:team@example.test\nExpires: 2090-01-01T00:00:00Z\n",
                "Canonical: https://example.test/other.txt\n",
            )
            .as_bytes(),
        );
        assert_eq!(row["details"]["state"], "canonical-mismatch");
        assert_eq!(row["details"]["canonicalMatches"], false);
    }

    #[test]
    fn checks_global_and_local_telephone_parameters() {
        for (number, state, syntax) in [
            ("+1-201-555-0123;ext=704", "valid", Some(true)),
            ("+1-201-555-0123;ext=%37%30%34", "valid", Some(true)),
            ("704;ext=12;phone-context=example.test", "valid", Some(true)),
            ("*#;phone-context=+1-201", "valid", Some(true)),
            ("+1-201-555-0123;ext=abc", "malformed", Some(false)),
            ("704", "malformed", Some(false)),
            ("704;phone-context=-example.test", "malformed", Some(false)),
            (
                "704;phone-context=example.test;ext=12",
                "malformed",
                Some(false),
            ),
            ("+1-201-555-0123;ext=1;ext=2", "malformed", Some(false)),
            ("+1-201-555-0123;ext=1;isub=123", "malformed", Some(false)),
            ("+1-201-555-0123;isub=123", "unmeasured", None),
            ("+1-201-555-0123;m-vendor=1", "unmeasured", None),
        ] {
            let text = format!("Contact: tel:{number}\nExpires: 2090-01-01T00:00:00Z\n");
            let row = validate(text.as_bytes());
            assert_eq!(row["details"]["state"], state, "{number}");
            assert_eq!(
                row["details"]["fields"][0]["syntaxValid"],
                json!(syntax),
                "{number}"
            );
        }
    }

    #[test]
    fn checks_the_cleartext_of_signed_resources_without_authenticating_it() {
        let row = validate(
            concat!(
                "-----BEGIN PGP SIGNED MESSAGE-----\r\nHash: SHA256\r\n\r\n",
                "Contact: mailto:team@example.test\r\nExpires: 2090-01-01T00:00:00Z\r\n",
                "-----BEGIN PGP SIGNATURE-----\r\n\r\nYWJj\r\n=AAAA\r\n",
                "-----END PGP SIGNATURE-----\r\n",
            )
            .as_bytes(),
        );
        assert_eq!(row["status"], "pass");
        assert_eq!(row["details"]["signatureVerification"], "not-performed");
    }
}
