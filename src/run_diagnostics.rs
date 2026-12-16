//! Run observations are samples, not audit findings. Never keep response bodies,
//! query strings, cookies or arbitrary error text in the progress stream.
use serde_json::{Value, json};

pub(crate) fn action(code: &str) -> &'static str {
    match code {
        "dns" => "Check the hostname and DNS resolution before retrying that URL.",
        "tls" => "Check the certificate and hostname before retrying HTTPS.",
        "redirect" => "Inspect the recorded redirect chain and destination policy.",
        "robots" => "Review the applicable robots.txt rules before changing crawl scope.",
        "rate-limited" => {
            "Wait for the server's retry interval and reduce request frequency before retrying affected URLs."
        }
        "timeout" | "deadline" => {
            "Check latency and retry only unfinished URLs with an appropriate timeout."
        }
        "browser" | "playwright-missing" => {
            "Check Chromium availability and rendering settings. HTTP evidence remains separate."
        }
        "save-failed" | "storage" => {
            "Check storage permissions and free space before saving again."
        }
        "cancelled" | "aborted" => {
            "The run was cancelled. Resume only if the remaining work is wanted."
        }
        "page-limit" => "Increase the page budget to cover remaining URLs.",
        "depth-limit" => "Review the configured link depth before expanding scope.",
        "http" | "http-error" => {
            "Inspect the status and response for this URL before deciding whether to retry."
        }
        "resource-exhausted" => "Free resources before resuming the interrupted run.",
        "private-address" => {
            "Verify that the destination is authorized and reachable under the network policy."
        }
        _ => "Review the recorded evidence and coverage gaps before retrying.",
    }
}

pub(crate) fn terminal(state: &mut Value, code: &str) {
    if let Some(reason) = state["diagnostics"].get("stopReason").cloned() {
        state["diagnostics"]["collectionStopReason"] = reason;
    }
    state["diagnostics"]["stopReason"] = json!(code);
    state["diagnostics"]["nextAction"] = json!(action(code));
}

pub(crate) fn observe(
    diagnostics: &mut Value,
    code: &str,
    url: &str,
    evidence: Value,
    progress: &mut impl FnMut(Value),
) {
    if diagnostics["samples"].get(code).is_some() {
        return;
    }
    let address = url::Url::parse(url).ok().map(|u| {
        let path: String = u.path().chars().take(180).collect();
        format!("{}{path}", u.origin().ascii_serialization())
    });
    diagnostics["samples"][code] =
        json!({"url":address,"observed":evidence,"nextAction":action(code)});
    progress(json!({"diagnostics":diagnostics}));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_evidence_survives_cancellation_without_secrets() {
        let mut d = json!({});
        for _ in 0..100 {
            observe(
                &mut d,
                "timeout",
                "https://user:secret@example.org/path?secret#secret",
                json!({"timeoutMs":3000}),
                &mut |_| {},
            );
        }
        let mut state = json!({"diagnostics":d});
        terminal(&mut state, "cancelled");
        assert_eq!(
            state["diagnostics"]["samples"].as_object().unwrap().len(),
            1
        );
        assert_eq!(
            state["diagnostics"]["samples"]["timeout"]["url"],
            "https://example.org/path"
        );
        assert!(!state.to_string().contains("secret"));
        assert_eq!(state["diagnostics"]["stopReason"], "cancelled");
    }
}
