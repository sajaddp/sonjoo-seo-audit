//! Only a reference crosses the config, journal and API boundaries.
use anyhow::{Context, Result, ensure};
use reqwest::{
    Proxy,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use url::Url;

pub(crate) const VARIABLE: &str = "SONJOO_NETWORK_PROFILE";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    name: String,
    origin: String,
    proxy: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    allow_mcp: bool,
}

pub(crate) struct NetworkProfile {
    pub origin: url::Origin,
    pub proxy: Option<Proxy>,
    pub headers: HeaderMap,
    secrets: Vec<String>,
}

pub(crate) fn validate(crawler: &Value) -> Result<()> {
    for key in [
        "proxy",
        "headers",
        "cookie",
        "authorization",
        "cookies",
        "request_headers",
    ] {
        ensure!(
            crawler.get(key).is_none(),
            "Use a local network_profile reference instead of inline credentials or routing settings"
        );
    }
    if let Some(value) = crawler.get("network_profile") {
        ensure!(
            value.as_str().is_some_and(|s| !s.is_empty()
                && s.len() <= 48
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))),
            "Use a network profile name of 1–48 letters, digits, underscores or hyphens"
        );
        ensure!(
            crawler["compare_crawler_responses"] != true,
            "Crawler comparisons require the public request profile"
        );
    }
    Ok(())
}

impl NetworkProfile {
    pub fn load(name: &str, target: &Url, mcp: bool) -> Result<Self> {
        let raw = std::env::var(VARIABLE).context("No local network profile configured")?;
        Self::parse(&raw, name, target, mcp)
    }
    pub(crate) fn parse(raw: &str, name: &str, target: &Url, mcp: bool) -> Result<Self> {
        ensure!(raw.len() <= 16384, "Local network profile exceeds 16 KiB");
        let s: Settings = serde_json::from_str(raw)
            .map_err(|_| anyhow::anyhow!("Invalid local network profile"))?;
        ensure!(
            s.name == name
                && s.origin == target.origin().ascii_serialization()
                && (!mcp || s.allow_mcp),
            "Local network profile is not authorized for this origin or caller"
        );
        ensure!(
            s.proxy.is_some() || !s.headers.is_empty(),
            "An empty network profile is not permitted"
        );
        let proxy = s.proxy.as_deref().map(parse_proxy).transpose()?;
        let mut headers = HeaderMap::new();
        let mut secrets = Vec::new();
        for (key, value) in s.headers {
            let key =
                HeaderName::from_bytes(key.as_bytes()).context("Invalid request header name")?;
            let k = key.as_str();
            ensure!(
                matches!(k, "accept" | "accept-language" | "authorization" | "cookie")
                    || k.starts_with("x-")
                        && !k.starts_with("x-forwarded")
                        && !matches!(
                            k,
                            "x-http-method-override"
                                | "x-method-override"
                                | "x-http-method"
                                | "x-original-url"
                                | "x-rewrite-url"
                                | "x-real-ip"
                        ),
                "Unsupported network profile header"
            );
            ensure!(
                !value.trim().is_empty()
                    && value.len() <= 4096
                    && !value.chars().any(char::is_control)
                    && !headers.contains_key(&key),
                "Invalid or duplicate network profile header"
            );
            let mut field =
                HeaderValue::from_str(&value).context("Invalid network profile header value")?;
            if !matches!(k, "accept" | "accept-language") {
                ensure!(
                    target.scheme() == "https"
                        || matches!(target.host(),Some(url::Host::Ipv4(ip)) if ip.is_loopback())
                        || matches!(target.host(),Some(url::Host::Ipv6(ip)) if ip.is_loopback()),
                    "Private headers require HTTPS or a literal loopback address"
                );
                field.set_sensitive(true);
                if k == "cookie" {
                    for pair in value.split(';') {
                        let (name, secret) = pair
                            .trim()
                            .split_once('=')
                            .context("Invalid profile cookie")?;
                        ensure!(
                            !name.is_empty() && !secret.is_empty(),
                            "Empty cookie name or value"
                        );
                        secrets.push(secret.to_owned());
                    }
                } else if k == "authorization" {
                    let (scheme, secret) = value
                        .split_once(' ')
                        .context("Use Basic or Bearer authentication")?;
                    ensure!(
                        matches!(scheme, "Basic" | "Bearer")
                            && !secret.is_empty()
                            && !secret.contains(char::is_whitespace),
                        "Invalid HTTP authorization"
                    );
                    if scheme == "Basic" {
                        use base64::{Engine, engine::general_purpose::STANDARD};
                        let decoded = STANDARD
                            .decode(secret)
                            .ok()
                            .and_then(|b| String::from_utf8(b).ok())
                            .context("Invalid Basic credentials")?;
                        let (user, password) = decoded
                            .split_once(':')
                            .context("Invalid Basic credentials")?;
                        ensure!(
                            !user.is_empty() && !password.is_empty(),
                            "Incomplete Basic credentials"
                        );
                        secrets.push(password.to_owned());
                    }
                    secrets.push(secret.to_owned());
                } else {
                    secrets.push(value);
                }
                ensure!(secrets.len() <= 32, "Too many credentials in local profile");
            }
            headers.insert(key, field);
        }
        Ok(Self {
            origin: target.origin(),
            proxy,
            headers,
            secrets,
        })
    }
    pub fn evidence(&self) -> Value {
        json!({"origin":self.origin.ascii_serialization(),"route":if self.proxy.is_some(){"socks5"}else{"direct"},
            "privateHeaders":!self.secrets.is_empty(),"authenticated":self.headers.contains_key("authorization")||self.headers.contains_key("cookie"),
            "publicCrawler":false})
    }
    // A server may echo a credential in HTML, a response header or a redirect.
    // Refuse the response before any cache, browser, report or journal sees it.
    pub fn check_response(&self, text: &str) -> Result<()> {
        ensure!(
            !self.secrets.iter().any(|s| text.contains(s)),
            "Local profile credential reflected in response; evidence withheld"
        );
        Ok(())
    }
    pub fn private(&self) -> bool {
        !self.secrets.is_empty()
    }
}

fn parse_proxy(raw: &str) -> Result<Proxy> {
    let url = Url::parse(raw).context("Invalid local proxy URL")?;
    ensure!(
        url.scheme() == "socks5"
            && url.host_str() == Some("127.0.0.1")
            && url.port().is_some_and(|p| p != 0)
            && matches!(url.path(), "" | "/")
            && url.query().is_none()
            && url.fragment().is_none(),
        "Use socks5://127.0.0.1:PORT with local DNS and no path, query or fragment"
    );
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 255
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    };
    ensure!(
        (url.username().is_empty() && url.password().is_none() && !raw.contains('@'))
            || (valid(url.username()) && url.password().is_some_and(valid)),
        "Invalid SOCKS5 username or password"
    );
    Proxy::all(url).map_err(|_| anyhow::anyhow!("Invalid SOCKS5 proxy configuration"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_profiles_are_origin_and_caller_bound() {
        let target = Url::parse("https://example.org/a").unwrap();
        let raw = r#"{"name":"lab","origin":"https://example.org","headers":{"Authorization":"Bearer abc-secret","Cookie":"sid=session-id","Accept-Language":"fa"}}"#;
        let profile = NetworkProfile::parse(raw, "lab", &target, false).unwrap();
        assert!(profile.check_response("value abc-secret").is_err());
        assert!(profile.check_response("sid=session-id").is_err());
        assert!(!profile.evidence().to_string().contains("secret"));
        assert!(NetworkProfile::parse(raw, "lab", &target, true).is_err());
        assert!(
            NetworkProfile::parse(
                raw,
                "lab",
                &Url::parse("https://example.org:8443/").unwrap(),
                false
            )
            .is_err()
        );
        assert!(
            NetworkProfile::parse(&raw.replace("Cookie", "Host"), "lab", &target, false).is_err()
        );
        for url in [
            "http://127.0.0.1:8080",
            "socks5h://127.0.0.1:1080",
            "socks5://host:123",
            "socks5://user@127.0.0.1:1080",
            "socks5://127.0.0.1:999/path",
        ] {
            assert!(parse_proxy(url).is_err());
        }
        assert!(parse_proxy("socks5://demo:password@127.0.0.1:1080").is_ok());
    }
}
