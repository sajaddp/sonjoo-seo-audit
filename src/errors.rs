//! Audit failure presentation shared by the CLI, HTTP runs and MCP runs.
use serde_json::{Value, json};
pub fn hint(code: &str) -> Option<&'static str> {
    Some(match code {
        "dns" => "Check the hostname for typos and that you are online.",
        "unreachable" => {
            "Nothing answered at that address. Check the URL and port, that the site is running, and any firewall or proxy in between."
        }
        "tls" => {
            "The HTTPS certificate was rejected. Check it is valid for this hostname and not expired, or audit the http:// URL if the site has no certificate."
        }
        "timeout" => "Try again, raise --timeout, or audit without --crawl.",
        "non-html" => "Point the audit at an HTML page rather than a file, API or feed.",
        "http-error" => "Make sure the URL is publicly reachable and returns 200.",
        "config" => "Check the --config path, or drop the flag to search for sonjoo.toml.",
        "rate-limited" => {
            "Try again later, lower --concurrency to 1, or set crawler.per_host_delay_ms (for example 2000) to space requests out."
        }
        "resource-exhausted" => {
            "Wait for other operations to finish or free memory. Increase crawler.memory_budget_bytes if the run budget is too low. Resume the crawl if it has a journal."
        }
        "save-failed" => "Run `sonjoo self doctor` to check the audit data directory.",
        "crawl-too-slow" => {
            "The site's Crawl-delay makes this crawl longer than allowed. Crawl fewer pages, raise the duration limit, or skip the Crawl-delay."
        }
        "private-address" => {
            "The address is loopback, private or link-local. From the CLI, dashboard or desktop app, a local or intranet site and the private hosts its start page redirects to are audited; other private hosts its pages point to are refused. Over MCP, every private host the run needs must be allowed: `sonjoo mcp --allow-private`, or one `--allow-host <host:port>` per host."
        }
        "playwright-missing" => {
            "Run `npx playwright install chromium`, or audit without --cwv to skip the browser render."
        }
        "no-pages" => {
            "The crawl found nothing to audit. Check robots.txt, the include/exclude patterns and that the start URL links to other pages."
        }
        "no-eligible-pages" => {
            "Check the URLs, HTTP statuses, robots.txt and Content-Type. Include at least one reachable HTML page, then run the audit again."
        }
        _ => return None,
    })
}
/// A diagnostic that can be returned without forwarding arbitrary error text.
pub fn agent_error(code: &str) -> Value {
    let (code, message) = match code {
        "aborted" => ("aborted", "Audit cancelled."),
        "audit-not-found" => ("audit-not-found", "The saved audit was not found."),
        "busy" => ("busy", "Another audit is running."),
        "cancelled" => ("cancelled", "The server is shutting down."),
        "config" => ("config", "The audit configuration could not be loaded."),
        "crawl-too-slow" => (
            "crawl-too-slow",
            "The crawl delay exceeds the available budget.",
        ),
        "dns" => ("dns", "The audit target could not be resolved."),
        "http-error" => ("http-error", "The target returned an HTTP error."),
        "invalid-arguments" => ("invalid-arguments", "The tool arguments are invalid."),
        "no-eligible-pages" | "no-pages" => ("no-pages", "No eligible pages could be audited."),
        "non-html" => ("non-html", "The audit target did not return HTML."),
        "private-address" => ("private-address", "The network policy blocked the target."),
        "rate-limited" => ("rate-limited", "The audit target limited requests."),
        "resource-exhausted" => (
            "resource-exhausted",
            "The audit lacks memory for safe progress.",
        ),
        "render-unavailable" | "playwright-missing" => {
            ("render-unavailable", "Browser rendering is unavailable.")
        }
        "save-failed" => ("save-failed", "The audit report could not be saved."),
        "run-not-completed" => ("run-not-completed", "The run has no completed report."),
        "run-not-found" => ("run-not-found", "The run was not found."),
        "run-result-expired" => ("run-result-expired", "The unsaved report has expired."),
        "timeout" => ("timeout", "The audit timed out."),
        "tls" => ("tls", "The TLS connection failed."),
        "unreachable" => ("unreachable", "The audit target could not be reached."),
        "usage" => ("usage", "The audit or report arguments are invalid."),
        _ => ("unknown", "Sonjoo could not complete the request."),
    };
    json!({"code": code, "message": message})
}

pub fn typed(code: &str, message: &str, explicit_hint: Option<&str>) -> Value {
    let message = message
        .strip_prefix(code)
        .and_then(|m| m.strip_prefix(':'))
        .map(str::trim_start)
        .unwrap_or(message);
    let mut value = json!({"code":code,"message":message});
    if let Some(h) = explicit_hint.or_else(|| hint(code)) {
        value["hint"] = json!(h);
    }
    value
}
pub fn classify_message(message: &str) -> Value {
    const CODES: [&str; 21] = [
        "dns",
        "unreachable",
        "tls",
        "timeout",
        "non-html",
        "http-error",
        "playwright-missing",
        "no-pages",
        "no-eligible-pages",
        "config",
        "private-address",
        "rate-limited",
        "resource-exhausted",
        "save-failed",
        "crawl-too-slow",
        "busy",
        "run-not-found",
        "aborted",
        "unknown",
        "usage",
        "audit-not-found",
    ];
    if let Some((prefix, _)) = message.split_once(':')
        && CODES.contains(&prefix)
    {
        return typed(prefix, message, None);
    }
    let lower = message.to_ascii_lowercase();
    let code = if lower.contains("dns")
        || lower.contains("getaddrinfo")
        || lower.contains("failed to lookup address")
    {
        "dns"
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "timeout"
    } else if lower.contains("connection refused") || lower.contains("network is unreachable") {
        "unreachable"
    } else if lower.contains("certificate") || lower.contains("tls") {
        "tls"
    } else if lower.contains("database is locked")
        || lower.contains("no space left on device")
        || lower.contains("database or disk is full")
        || lower.contains("disk i/o error")
    {
        "save-failed"
    } else if lower.contains("config") {
        "config"
    } else {
        "unknown"
    };
    typed(code, message, None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_envelopes_match_actual_source_errors() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/error-envelope-reference.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            assert_eq!(
                classify_message(case["input"].as_str().unwrap()),
                case["expected"]
            );
        }
    }
    #[test]
    fn unknown_error_is_not_relabelled_as_measured_success() {
        assert_eq!(
            classify_message("Unexpected worker failure"),
            json!({"code":"unknown","message":"Unexpected worker failure"})
        );
    }
}
