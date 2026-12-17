//! Optional post-crawl evidence. Only the running dashboard holds OAuth credentials.
use super::{Batch, Observation, Outcome};
use crate::storage::Store;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::blocking::{Client, RequestBuilder};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    time::{Duration, Instant},
};
use url::{Url, form_urlencoded};

pub(super) const LIMIT: usize = 1000;
const SCOPE: &str = "https://www.googleapis.com/auth/webmasters.readonly";
const SITES: &str = "https://www.googleapis.com/webmasters/v3/sites";
pub(crate) const CALLBACK: &str = "/oauth/google";
const INVALID: &str = "Google returned incomplete or invalid Search Console data.";
const EXPIRED: &str = "Search Console access expired or was revoked. Reconnect to Google.";
const QUOTA: &str =
    "Search Console quota reached. Try again later or after the daily quota resets.";

#[derive(Deserialize)]
pub(crate) struct DesktopClient {
    client_id: String,
    client_secret: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    Connect {
        installed: DesktopClient,
    },
    Status,
    Properties,
    Analytics {
        property: String,
        start: String,
        end: String,
    },
    Disconnect,
}

#[derive(Default)]
pub(crate) enum Session {
    #[default]
    Disconnected,
    Pending {
        client: DesktopClient,
        verifier: String,
        state: String,
        expires: Instant,
    },
    Connected {
        token: String,
        expires: Instant,
        properties: Vec<String>,
    },
}

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(15))
        .build()
        .ok()
        .context("Could not initialize the Search Console client.")
}

fn form(endpoint: &str, fields: &[(&str, &str)]) -> Result<RequestBuilder> {
    let body = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    Ok(client()?
        .post(endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body))
}

// Never include provider bodies, URLs, credentials or authorization codes in errors.
fn send(request: RequestBuilder) -> Result<Value> {
    let response = request.send().map_err(|e| {
        if e.is_timeout() {
            anyhow::anyhow!("Google timed out. Retry later.")
        } else {
            anyhow::anyhow!("Could not reach Google. Check your network and retry.")
        }
    })?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    const MAX: u64 = 4 * 1024 * 1024;
    response
        .take(MAX + 1)
        .read_to_end(&mut body)
        .ok()
        .context(INVALID)?;
    ensure!(
        body.len() as u64 <= MAX,
        "Search Console response exceeded 4 MiB."
    );
    decode(status, &body)
}

fn decode(status: u16, body: &[u8]) -> Result<Value> {
    let data = serde_json::from_slice::<Value>(body).unwrap_or_default();
    match status {
        200 if data.is_object() => Ok(data),
        200 => bail!(INVALID),
        401 => bail!(EXPIRED),
        429 => bail!(QUOTA),
        403 if data["error"]["status"] == "RESOURCE_EXHAUSTED"
            || data["error"]["errors"].as_array().is_some_and(|errors| {
                errors.iter().any(|e| {
                    matches!(
                        e["reason"].as_str(),
                        Some(
                            "quotaExceeded"
                                | "dailyLimitExceeded"
                                | "rateLimitExceeded"
                                | "userRateLimitExceeded"
                        )
                    )
                })
            }) =>
        {
            bail!(QUOTA)
        }
        403 => bail!(
            "Google denied permission. Check property access and enable the Search Console API."
        ),
        400 => bail!("Google rejected the request. Check your OAuth client, selection and dates."),
        _ => bail!("Google data unavailable (HTTP {status}). Try again later."),
    }
}

fn redirect(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK}")
}

impl Session {
    fn expire(&mut self) {
        if let Self::Pending { expires, .. } | Self::Connected { expires, .. } = self
            && Instant::now() >= *expires
        {
            *self = Self::Disconnected;
        }
    }

    fn connect(&mut self, client: DesktopClient, port: u16) -> Result<Value> {
        ensure!(
            !matches!(self, Self::Connected { .. }),
            "Disconnect before changing accounts."
        );
        ensure!(
            client.client_id.ends_with(".apps.googleusercontent.com")
                && client.client_id.len() <= 256
                && (1..=256).contains(&client.client_secret.len()),
            "Select a Google Desktop app OAuth client JSON file."
        );
        let verifier = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", client.client_id.as_str()),
            ("redirect_uri", &redirect(port)),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("access_type", "online"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        *self = Self::Pending {
            client,
            verifier,
            state,
            expires: Instant::now() + Duration::from_secs(300),
        };
        Ok(json!({"authorizationUrl": url}))
    }

    pub(crate) fn callback(&mut self, query: &str, port: u16) -> Result<()> {
        self.expire();
        let params: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
        let single = |name| {
            let mut values = params.iter().filter(|(k, _)| k == name);
            let value = values.next()?.1.as_ref();
            (values.next().is_none() && !value.is_empty()).then_some(value)
        };
        ensure!(
            matches!(self, Self::Pending {state, ..} if Some(state.as_str()) == single("state")),
            "Invalid or expired authorization. Start again from Sonjoo."
        );
        let Self::Pending {
            client, verifier, ..
        } = std::mem::take(self)
        else {
            unreachable!()
        };
        let code = single("code").context("Authorization was not granted. Return to Sonjoo.")?;
        let request = form(
            "https://oauth2.googleapis.com/token",
            &[
                ("client_id", &client.client_id),
                ("client_secret", &client.client_secret),
                ("redirect_uri", &redirect(port)),
                ("grant_type", "authorization_code"),
                ("code_verifier", &verifier),
                ("code", code),
            ],
        )?;
        self.authorize(send(request)?)
    }

    fn authorize(&mut self, data: Value) -> Result<()> {
        ensure!(
            data["scope"] == SCOPE && data["token_type"] == "Bearer",
            "Grant only read-only Search Console access."
        );
        let token = data["access_token"]
            .as_str()
            .filter(|v| !v.is_empty())
            .context(INVALID)?;
        let seconds = data["expires_in"]
            .as_u64()
            .filter(|v| *v > 0)
            .context(INVALID)?;
        *self = Self::Connected {
            token: token.into(),
            expires: Instant::now() + Duration::from_secs(seconds.min(3600)),
            properties: Vec::new(),
        };
        Ok(())
    }

    pub(crate) fn run(
        &mut self,
        action: Action,
        port: u16,
        store: &Store,
        audit: &str,
    ) -> Result<Value> {
        self.expire();
        match action {
            Action::Connect { installed } => return self.connect(installed, port),
            Action::Status => {
                return Ok(match self {
                    Self::Connected { properties, .. } => {
                        json!({"connected":true,"properties":properties})
                    }
                    Self::Pending { .. } => json!({"pending":true}),
                    _ => json!({"connected":false}),
                });
            }
            Action::Disconnect => {
                if let Self::Connected { token, .. } = std::mem::take(self) {
                    let response =
                        form("https://oauth2.googleapis.com/revoke", &[("token", &token)])
                            .and_then(|request| Ok(request.send()?.status()));
                    ensure!(
                        response.is_ok_and(|status| status.is_success()),
                        "Disconnected locally. Google did not confirm revocation. Remove access in your Google Account."
                    );
                }
                return Ok(json!({"connected":false}));
            }
            _ => {}
        }
        let Self::Connected {
            token, properties, ..
        } = self
        else {
            bail!(EXPIRED)
        };
        let result = match action {
            Action::Properties => {
                send(client()?.get(SITES).bearer_auth(&*token)).and_then(|data| {
                    *properties = verified_sites(data)?;
                    Ok(json!({"connected":true,"properties":properties}))
                })
            }
            Action::Analytics {
                property,
                start,
                end,
            } => {
                ensure!(
                    properties.contains(&property),
                    "Select a verified Search Console property."
                );
                let request = analytics_request(token, &property, &start, &end)?;
                send(request)
                    .and_then(|data| analytics(store, audit, &property, &start, &end, data))
            }
            _ => unreachable!(),
        };
        if result.as_ref().is_err_and(|e| e.to_string() == EXPIRED) {
            *self = Self::Disconnected;
        }
        result
    }
}

fn verified_sites(data: Value) -> Result<Vec<String>> {
    let mut sites = Vec::new();
    for site in data.get("siteEntry").map_or(Ok(&[][..]), |v| {
        v.as_array().map(Vec::as_slice).context(INVALID)
    })? {
        if matches!(
            site["permissionLevel"].as_str(),
            Some("siteOwner" | "siteFullUser" | "siteRestrictedUser")
        ) {
            let property = site["siteUrl"].as_str().context(INVALID)?;
            if property
                .strip_prefix("sc-domain:")
                .is_some_and(|d| !d.is_empty())
                || crate::context::validate_url(property).is_ok()
            {
                sites.push(property.to_owned());
            }
        }
    }
    sites.sort_unstable();
    sites.dedup();
    Ok(sites)
}

pub(super) fn contains(property: &str, page: &str) -> bool {
    let Ok(url) = crate::context::validate_url(page) else {
        return false;
    };
    if let Some(domain) = property.strip_prefix("sc-domain:") {
        return url.domain().is_some_and(|host| {
            host == domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        });
    }
    crate::context::validate_url(property).is_ok_and(|prefix| {
        url.origin() == prefix.origin() && url.as_str().starts_with(prefix.as_str())
    })
}

fn analytics_request(
    token: &str,
    property: &str,
    start: &str,
    end: &str,
) -> Result<RequestBuilder> {
    let date = |v: &str| v.len() == 10 && v.parse::<jiff::civil::Date>().is_ok();
    ensure!(
        date(start) && date(end) && start <= end,
        "Choose an ordered date range (YYYY-MM-DD)."
    );
    let mut url = Url::parse(SITES)?;
    url.path_segments_mut()
        .unwrap()
        .extend([property, "searchAnalytics", "query"]);
    Ok(client()?.post(url).bearer_auth(token).json(&json!({
        "startDate":start,"endDate":end,"dimensions":["page"],"type":"web",
        "aggregationType":"byPage","dataState":"final","rowLimit":LIMIT,
    })))
}

fn analytics(
    store: &Store,
    audit: &str,
    property: &str,
    start: &str,
    end: &str,
    data: Value,
) -> Result<Value> {
    let mut rows = Vec::new();
    if let Some(items) = data.get("rows") {
        let items = items
            .as_array()
            .filter(|r| r.len() <= LIMIT)
            .context(INVALID)?;
        for (index, item) in items.iter().enumerate() {
            let input = item["keys"][0].as_str().context(INVALID)?;
            ensure!(contains(property, input), INVALID);
            let mut values = Vec::new();
            for field in ["clicks", "impressions", "ctr", "position"] {
                let value = item[field]
                    .as_f64()
                    .filter(|v| *v >= 0.0)
                    .context(INVALID)?;
                ensure!(field != "ctr" || value <= 1.0, INVALID);
                values.push(value.to_string());
            }
            rows.push(Observation {
                row: index + 1,
                input: input.into(),
                values,
                outcome: Outcome::Unmatched,
            });
        }
    }
    let batch = Batch {
        fields: ["Clicks", "Impressions", "CTR (ratio)", "Average position"]
            .map(String::from)
            .into(),
        rows,
        note: None,
    };
    let source = format!("Search Console · {property} · {start} – {end} PT · Web (final)");
    let id = batch
        .save(store, audit, &source, end, Some(property))?
        .context("Saved crawl not found.")?;
    Ok(json!({"batch":id}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::evidence::View;

    fn fixture() -> Result<(tempfile::TempDir, Store, String)> {
        let temp = tempfile::tempdir()?;
        let store = Store::at(temp.path().join("audit.db"))?;
        let audit = store.save(&json!({
            "url":"https://example.test/","timestamp":crate::engine::now(),"overallScore":71,
            "crawledPages":3,"categoryResults":[],
            "extras":{"crawlIndex":{"scope":{"entry":"https://example.test/"},"links":[],"rows":[
                {"url":"https://example.test/a","status":200,"indexability":"indexable"},
                {"url":"https://example.test/b","status":404},
                {"url":"https://other.test/c","status":200}
            ]}}
        }), "cli")?;
        Ok((temp, store, audit))
    }

    #[test]
    fn desktop_oauth_is_read_only_bound_and_single_use() -> Result<()> {
        let mut session = Session::default();
        let result = session.connect(
            DesktopClient {
                client_id: "id.apps.googleusercontent.com".into(),
                client_secret: "private".into(),
            },
            4444,
        )?;
        assert!(!result.to_string().contains("private"));
        let url = Url::parse(result["authorizationUrl"].as_str().unwrap())?;
        let query = url
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(query["scope"], SCOPE);
        assert_eq!(query["redirect_uri"], "http://127.0.0.1:4444/oauth/google");
        let Session::Pending { verifier, .. } = &session else {
            panic!()
        };
        assert_eq!(
            query["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
        );
        assert!(session.callback("state=wrong&code=secret", 4444).is_err());
        assert!(matches!(session, Session::Pending { .. }));
        assert!(
            session
                .callback(
                    &format!("state={}&error=access_denied", query["state"]),
                    4444
                )
                .is_err()
        );
        assert!(matches!(session, Session::Disconnected));
        assert!(
            session
                .callback(&format!("state={}&code=replay", query["state"]), 4444)
                .is_err()
        );
        let mut data = json!({"scope":"write","token_type":"Bearer","access_token":"private","expires_in":3600});
        assert!(session.authorize(data.clone()).is_err());
        data["scope"] = json!(SCOPE);
        session.authorize(data)?;
        let (_tmp, store, id) = fixture()?;
        let status = session.run(Action::Status, 4444, &store, &id)?;
        assert_eq!(status, json!({"connected":true,"properties":[]}));
        assert!(
            session
                .run(
                    Action::Analytics {
                        property: "sc-domain:example.test".into(),
                        start: "2026-01-01".into(),
                        end: "2026-01-02".into()
                    },
                    4444,
                    &store,
                    &id
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn properties_dates_and_page_query_are_scoped() -> Result<()> {
        let sites = verified_sites(json!({"siteEntry":[
            {"siteUrl":"sc-domain:example.test","permissionLevel":"siteFullUser"},
            {"siteUrl":"https://example.test/blog/","permissionLevel":"siteRestrictedUser"},
            {"siteUrl":"https://other.test/","permissionLevel":"siteUnverifiedUser"}
        ]}))?;
        assert_eq!(
            sites,
            ["https://example.test/blog/", "sc-domain:example.test"]
        );
        assert!(contains(&sites[1], "http://shop.example.test/a"));
        assert!(!contains(&sites[1], "http://notexample.test/a"));
        assert!(!contains(&sites[0], "https://example.test/blogger/"));
        assert!(!contains(&sites[0], "https://example.test/blog/../private"));
        assert!(!contains(&sites[0], "https://user:pass@example.test/blog/"));
        assert!(analytics_request("private", &sites[0], "2026-02-29", "2026-03-01").is_err());
        assert!(analytics_request("private", &sites[0], "2026-02-28", "2026-02-01").is_err());
        let request =
            analytics_request("private", &sites[0], "2026-02-01", "2026-02-28")?.build()?;
        assert_eq!(
            request.url().as_str(),
            "https://www.googleapis.com/webmasters/v3/sites/https:%2F%2Fexample.test%2Fblog%2F/searchAnalytics/query"
        );
        let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap())?;
        assert_eq!(body["dimensions"], json!(["page"]));
        assert_eq!(body["rowLimit"], LIMIT);
        assert!(!body.to_string().contains("private"));
        Ok(())
    }

    #[test]
    fn analytics_retains_missing_and_discovery_without_altering_the_audit() -> Result<()> {
        let (_tmp, store, id) = fixture()?;
        let original = store.report(&id)?;
        let save = |value| {
            analytics(
                &store,
                &id,
                "sc-domain:example.test",
                "2026-01-01",
                "2026-01-31",
                value,
            )
        };
        save(json!({"rows":[
            {"keys":["https://example.test/a"],"clicks":0,"impressions":5,"ctr":0,"position":3.5},
            {"keys":["https://example.test/new"],"clicks":3,"impressions":6,"ctr":0.5,"position":2}
        ]}))?;
        let view = View::load(&store, &id, None, None, "", "")?.unwrap();
        assert_eq!(view.counts["missing"], 1);
        assert_eq!(view.rows[0][6..], ["0", "5", "0", "3.5"]);
        assert_eq!(view.rows[1][0], "unmatched");
        assert_eq!(view.rows[2][1], "https://example.test/b");
        assert!(view.rows[2][6..].iter().all(String::is_empty));
        assert!(view.note.as_ref().unwrap().contains("incomplete"));
        assert!(save(json!({"rows":[{"keys":["https://other.test/c"]}]})).is_err());
        save(json!({"responseAggregationType":"byPage"}))?;
        let empty = View::load(&store, &id, None, view.batch, "missing", "")?.unwrap();
        assert_eq!(empty.rows.len(), 2);
        assert_eq!(empty.imports.len(), 2);
        assert_eq!(store.report(&id)?, original);
        Ok(())
    }

    #[test]
    fn errors_distinguish_quota_and_permission_without_provider_text() {
        assert_eq!(decode(429, b"secret").unwrap_err().to_string(), QUOTA);
        assert_eq!(
            decode(
                403,
                br#"{"error":{"errors":[{"reason":"userRateLimitExceeded"}]}}"#
            )
            .unwrap_err()
            .to_string(),
            QUOTA
        );
        assert!(
            decode(403, b"secret")
                .unwrap_err()
                .to_string()
                .contains("permission")
        );
        for status in [200, 400, 401, 403, 429, 503] {
            assert!(
                !decode(status, b"secret")
                    .unwrap_err()
                    .to_string()
                    .contains("secret")
            );
        }
    }
}
