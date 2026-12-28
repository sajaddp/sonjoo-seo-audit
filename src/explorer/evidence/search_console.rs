//! Optional audit evidence. Only the running dashboard holds OAuth credentials.
use super::{Batch, Observation, Outcome, Page};
use crate::storage::Store;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{
    StatusCode,
    blocking::{Client, RequestBuilder},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::Read,
    time::{Duration, Instant},
};
use url::{Url, form_urlencoded};

const PAGE_SIZE: usize = 1000;
const CSV_LIMIT: usize = 10_000;
pub(super) const LIMIT: usize = 20_000;
pub(super) const MISSING_SAMPLE: usize = 1000;
const CSV_BYTES: usize = 1536 * 1024;
pub(crate) const GA_SCOPE: &str = "https://www.googleapis.com/auth/analytics.readonly";
pub(crate) const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const SCOPE: &str = "https://www.googleapis.com/auth/webmasters.readonly";
const SITES: &str = "https://www.googleapis.com/webmasters/v3/sites";
pub(crate) const CALLBACK: &str = "/oauth/google";
const INVALID: &str = "Google returned incomplete or invalid Search Console data.";
const EXPIRED: &str = "Search Console access expired or was revoked. Reconnect to Google.";
const QUOTA: &str =
    "Search Console quota reached. Try again later or after the daily quota resets.";

pub(super) const CSV_SOURCE: &str = "Search Console · Pages.csv · Imported";

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Input {
    Csv { input: String },
    Google(Analytics),
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Analytics {
    property: String,
    start: String,
    end: String,
    #[serde(default)]
    include_queries: bool,
    #[serde(default)]
    include_devices: bool,
    compare: Option<Period>,
    #[serde(skip_serializing)]
    request_limit: Option<usize>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Period {
    start: String,
    end: String,
}

// Kept separate from reusable audit options, scores and exported reports.
pub(crate) struct Snapshot {
    batch: Batch,
    source: String,
    date: String,
    property: Option<String>,
}

impl Snapshot {
    pub(crate) fn csv(input: &str) -> Result<Self> {
        Ok(Self {
            batch: pages_csv(input)?,
            source: CSV_SOURCE.into(),
            date: crate::engine::now()[..10].into(),
            property: None,
        })
    }

    pub(crate) fn attach(mut self, report: &mut crate::engine::SpooledAudit) {
        use crate::explorer::{Source, SourceRows};
        let single;
        let mut inventory = if let Some(index) = &report.inventory {
            Source {
                header: index.header.clone(),
                run: Value::Null,
                rows: SourceRows::Staged(index, &report.budget),
            }
        } else {
            single = json!({"rows":[{"url":report.header["url"],"status":report.header["page"]["responseStatus"],"title":report.header["page"]["title"]}]});
            Source::borrowed(&single).expect("single page row")
        };
        inventory.run = json!({"crawlFilters":report.header["run"]["crawlFilters"]});
        let scope = self
            .property
            .as_deref()
            .map_or(super::Scope::PagesCsv, super::Scope::Property);
        // A failed optional match must not discard a completed audit or expose partial totals.
        if let Err(error) = self.batch.join(&inventory, scope) {
            self.batch.rows.clear();
            self.batch.queries = None;
            self.batch.note = Some(format!("Could not match Search Console pages. {error}"));
        }
        report.search_console = Some(Box::new(self));
    }

    pub(crate) fn insert(&self, db: &rusqlite::Connection, id: &str) -> Result<()> {
        self.batch.insert(db, id, &self.source, &self.date)?;
        Ok(())
    }

    pub(crate) fn results(&self) -> Value {
        json!({"performance": results(&self.source, &self.date, &self.batch)})
    }
}

fn results(source: &str, date: &str, batch: &Batch) -> Value {
    let mut view = super::View::default();
    view.compare(batch, None, "", "");
    let mut result = json!({"source":source,"date":date,"note":batch.note,"fields":batch.fields,"rows":view.rows});
    if let Some(queries) = &batch.queries {
        result["queries"] = json!(queries);
    }
    result
}

pub(crate) fn saved_results(store: &Store, audit: &str) -> Result<Value> {
    let db = store.connection()?;
    let mut latest = db.prepare(
        "SELECT source,data,observed FROM url_evidence_imports
        WHERE audit_id=? AND source GLOB ? ORDER BY id DESC LIMIT 1",
    )?;
    let mut output = json!({});
    for (key, pattern) in [
        ("performance", "Search Console · *"),
        ("inspection", "URL Inspection · Google index snapshot · *"),
    ] {
        if let Some(row) = latest.query([audit, pattern])?.next()? {
            let batch = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
            output[key] = results(row.get_ref(0)?.as_str()?, row.get_ref(2)?.as_str()?, &batch);
        }
    }
    Ok(output)
}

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
    Analytics(Analytics),
    InspectionPreview {
        property: String,
        urls: Vec<String>,
    },
    Inspect {
        property: String,
        url: String,
        #[serde(default, rename = "pendingOnly")]
        pending_only: bool,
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
        scope: &'static str,
        state: String,
        expires: Instant,
    },
    Connected {
        token: String,
        expires: Instant,
        properties: Vec<String>,
        pending: Option<Box<SearchProgress>>,
    },
}

pub(crate) fn client() -> Result<Client> {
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

pub(crate) fn quota_exceeded(data: &Value) -> bool {
    data["error"]["status"] == "RESOURCE_EXHAUSTED"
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
        })
}

fn decode(status: u16, body: &[u8]) -> Result<Value> {
    let data = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let (code, message) = match status {
        200 if data.is_object() => return Ok(data),
        200 => (StatusCode::BAD_GATEWAY, INVALID),
        401 => (StatusCode::UNAUTHORIZED, EXPIRED),
        429 => (StatusCode::TOO_MANY_REQUESTS, QUOTA),
        403 if quota_exceeded(&data) => (StatusCode::TOO_MANY_REQUESTS, QUOTA),
        403 => (
            StatusCode::FORBIDDEN,
            "Google denied permission. Check property access and enable the Search Console API.",
        ),
        400 => (
            StatusCode::BAD_REQUEST,
            "Google rejected the request. Check your OAuth client, selection and dates.",
        ),
        _ => (
            StatusCode::BAD_GATEWAY,
            "Google data unavailable. Try again later.",
        ),
    };
    Err(anyhow::Error::msg(code).context(message))
}

fn redirect(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK}")
}

impl Session {
    pub(crate) fn expire(&mut self) {
        if let Self::Pending { expires, .. } | Self::Connected { expires, .. } = self
            && Instant::now() >= *expires
        {
            *self = Self::Disconnected;
        }
    }

    pub(crate) fn connect(
        &mut self,
        client: DesktopClient,
        port: u16,
        scope: &'static str,
    ) -> Result<Value> {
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
        let state = format!(
            "{}{}",
            match scope {
                DRIVE_SCOPE => "drive.",
                GA_SCOPE => "ga.",
                _ => "",
            },
            URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
        );
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", client.client_id.as_str()),
            ("redirect_uri", &redirect(port)),
            ("response_type", "code"),
            ("scope", scope),
            ("access_type", "online"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        *self = Self::Pending {
            client,
            verifier,
            scope,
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
            client,
            verifier,
            scope,
            ..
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
        self.authorize(send(request)?, scope)
    }

    fn authorize(&mut self, data: Value, scope: &str) -> Result<()> {
        ensure!(
            data["scope"] == scope && data["token_type"] == "Bearer",
            "Grant only the requested Google permission."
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
            pending: None,
        };
        Ok(())
    }

    pub(crate) fn performance(
        &mut self,
        target: &str,
        request: Analytics,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Snapshot> {
        self.expire();
        let Self::Connected {
            token,
            properties,
            pending,
            ..
        } = self
        else {
            return Err(anyhow::Error::msg(StatusCode::UNAUTHORIZED).context(EXPIRED));
        };
        ensure!(
            properties.contains(&request.property),
            "Select a verified Search Console property."
        );
        ensure!(
            contains(&request.property, target),
            "Choose a Search Console property that covers the audit URL."
        );
        let data = request.fetch(token, pending, cancelled);
        if data
            .as_ref()
            .is_err_and(|e| e.downcast_ref::<StatusCode>() == Some(&StatusCode::UNAUTHORIZED))
        {
            *self = Self::Disconnected;
        }
        analytics_snapshot(&request.property, &request.start, &request.end, data?)
    }

    pub(crate) fn run(
        &mut self,
        action: Action,
        port: u16,
        store: &Store,
        audit: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.expire();
        match action {
            Action::Connect { installed } => return self.connect(installed, port, SCOPE),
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
            token,
            properties,
            pending,
            ..
        } = self
        else {
            return Err(anyhow::Error::msg(StatusCode::UNAUTHORIZED).context(EXPIRED));
        };
        if let Action::Analytics(Analytics { property, .. })
        | Action::Inspect { property, .. }
        | Action::InspectionPreview { property, .. } = &action
        {
            ensure!(
                properties.contains(property),
                "Select a verified Search Console property."
            );
        }
        let result = match action {
            Action::Properties => {
                send(client()?.get(SITES).bearer_auth(&*token)).and_then(|data| {
                    *properties = verified_sites(data)?;
                    Ok(json!({"connected":true,"properties":properties}))
                })
            }
            Action::Analytics(request) => {
                ensure!(store.has_native_audit(audit)?, "Saved audit not found.");
                request.fetch(token, pending, cancelled).and_then(|data| {
                    analytics(
                        store,
                        audit,
                        &request.property,
                        &request.start,
                        &request.end,
                        data,
                    )
                })
            }
            Action::InspectionPreview { property, urls } => {
                inspection_preview(store, audit, &property, urls)
            }
            Action::Inspect {
                property,
                url,
                pending_only,
            } => {
                // Check again under the session lock, in case another tab finished this URL.
                if pending_only {
                    let saved = inspection_preview(store, audit, &property, vec![url.clone()])?;
                    let values = &saved["pages"][url.as_str()];
                    if values.is_array() {
                        return Ok(json!({"retained":true,"values":values}));
                    }
                }
                let (page, request) = inspection_request(token, &property, &url, store, audit)?;
                ensure!(!cancelled(), "URL inspection cancelled.");
                send(request)
                    .and_then(|data| inspection(store, audit, &property, page, data, pending_only))
            }
            _ => unreachable!(),
        };
        if result
            .as_ref()
            .is_err_and(|e| e.downcast_ref::<StatusCode>() == Some(&StatusCode::UNAUTHORIZED))
        {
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

// Keep only the interrupted request, scoped to this OAuth session. Offsets
// count provider rows, including duplicates. Joins deduplicate afterwards.
pub(crate) struct SearchProgress {
    key: String,
    completed: Value,
    current: Vec<Value>,
}

fn fetch_pages(
    rows: &mut Vec<Value>,
    cancelled: &dyn Fn() -> bool,
    mut fetch: impl FnMut(usize) -> Result<Value>,
) -> Result<()> {
    while rows.len() < LIMIT {
        ensure!(
            !cancelled(),
            "Search Analytics cancelled. No partial data saved."
        );
        let mut reply = fetch(rows.len()).map_err(|error| {
            let message = format!(
                "Search Analytics interrupted after {} rows. No partial data saved. {error} Retry with the same settings to resume.",
                rows.len()
            );
            error.context(message)
        })?;
        let object = reply.as_object_mut().context(INVALID)?;
        let Some(page) = object.remove("rows") else {
            break;
        };
        let Value::Array(page) = page else {
            anyhow::bail!(INVALID)
        };
        ensure!(page.len() <= PAGE_SIZE, INVALID);
        let last = page.len() < PAGE_SIZE;
        rows.extend(page);
        if last {
            break;
        }
    }
    Ok(())
}

// Keep page totals independent of Google's more selective query breakdown.
impl Analytics {
    fn fetch(
        &self,
        token: &str,
        pending: &mut Option<Box<SearchProgress>>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Value> {
        self.collect(pending, cancelled, |start, end, dimensions, offset| {
            send(analytics_request(
                token,
                &self.property,
                start,
                end,
                offset,
                dimensions,
            )?)
        })
    }

    fn collect(
        &self,
        pending: &mut Option<Box<SearchProgress>>,
        cancelled: &dyn Fn() -> bool,
        mut fetch: impl FnMut(&str, &str, &[&str], usize) -> Result<Value>,
    ) -> Result<Value> {
        ensure!(
            self.include_queries || (!self.include_devices && self.compare.is_none()),
            "Enable query analysis first."
        );
        if let Some(previous) = &self.compare {
            validate_period(&previous.start, &previous.end)?;
            ensure!(
                previous.end < self.start,
                "Choose an earlier, non-overlapping comparison period."
            );
        }
        let mut remaining = self.request_limit.unwrap_or(120);
        ensure!(
            (1..=120).contains(&remaining),
            "Choose 1–120 Search Analytics requests."
        );
        let key = serde_json::to_string(self)?;
        if pending.as_ref().is_none_or(|p| p.key != key) {
            *pending = Some(Box::new(SearchProgress {
                key,
                completed: json!({}),
                current: Vec::new(),
            }));
        }
        let progress = pending.as_mut().context(INVALID)?;
        let mut read = |name: &str, start: &str, end: &str, dimensions: &[&str]| -> Result<()> {
            if progress.completed.get(name).is_some() {
                return Ok(());
            }
            fetch_pages(&mut progress.current, cancelled, |offset| {
                ensure!(remaining > 0, "Request limit reached.");
                remaining -= 1;
                fetch(start, end, dimensions, offset)
            })?;
            progress.completed[name] = Value::Array(std::mem::take(&mut progress.current));
            ensure!(
                !cancelled(),
                "Search Analytics cancelled. No partial data saved."
            );
            Ok(())
        };
        read("rows", &self.start, &self.end, &["page"])?;
        if self.include_queries {
            read("queryRows", &self.start, &self.end, &["query", "page"])?;
            if self.include_devices {
                read(
                    "deviceRows",
                    &self.start,
                    &self.end,
                    &["query", "page", "device"],
                )?;
            }
            if let Some(previous) = &self.compare {
                read("totals", &self.start, &self.end, &["query"])?;
                read("previousTotals", &previous.start, &previous.end, &["query"])?;
                read(
                    "previousRows",
                    &previous.start,
                    &previous.end,
                    &["query", "page"],
                )?;
                progress.completed["period"] = json!(previous);
            }
        }
        let data = pending.take().context(INVALID)?.completed;
        Ok(data)
    }
}

fn validate_period(start: &str, end: &str) -> Result<()> {
    let date = |v: &str| v.len() == 10 && v.parse::<jiff::civil::Date>().is_ok();
    ensure!(
        date(start) && date(end) && start <= end,
        "Choose an ordered date range (YYYY-MM-DD)."
    );
    Ok(())
}

fn analytics_request(
    token: &str,
    property: &str,
    start: &str,
    end: &str,
    offset: usize,
    dimensions: &[&str],
) -> Result<RequestBuilder> {
    validate_period(start, end)?;
    let aggregation = if dimensions == ["query"] {
        "byProperty"
    } else {
        "byPage"
    };
    let mut url = Url::parse(SITES)?;
    url.path_segments_mut()
        .unwrap()
        .extend([property, "searchAnalytics", "query"]);
    Ok(client()?.post(url).bearer_auth(token).json(&json!({
        "startDate":start,"endDate":end,"dimensions":dimensions,"type":"web",
        "aggregationType":aggregation,"dataState":"final","rowLimit":PAGE_SIZE,"startRow":offset,
    })))
}

fn page_metrics(rows: Vec<Observation>) -> Batch {
    Batch {
        queries: None,
        fields: ["Clicks", "Impressions", "CTR (ratio)", "Average position"]
            .map(String::from)
            .into(),
        rows,
        note: None,
    }
}

// The Performance export has one file per dimension. Never treat queries or
// country names as URLs, or guess a Search Console property from a page.
pub(super) fn pages_csv(input: &str) -> Result<Batch> {
    ensure!(
        input.len() <= CSV_BYTES && !input.contains('\0'),
        "Use a Pages.csv file up to 1.5 MiB without NUL characters."
    );
    const HEADER: &str = "Choose Pages.csv from the Search Console Performance export. Expected Top pages, Clicks, Impressions, CTR and Position.";
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(input.as_bytes());
    let headers = reader.headers().ok().context(HEADER)?;
    let names: Vec<_> = headers.iter().map(str::to_ascii_lowercase).collect();
    ensure!(
        names.len() == 5
            && matches!(names[0].as_str(), "top pages" | "page" | "pages" | "url")
            && names[1..4] == ["clicks", "impressions", "ctr"]
            && matches!(names[4].as_str(), "position" | "average position"),
        HEADER
    );

    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        ensure!(index < CSV_LIMIT, "Use at most 10,000 pages.");
        let row = index + 2;
        let record = record
            .ok()
            .with_context(|| format!("Expected five columns in Pages.csv row {row}."))?;
        let input = &record[0];
        ensure!(
            crate::context::validate_url(input).is_ok(),
            "Invalid page URL in Pages.csv row {row}."
        );
        let mut values = Vec::new();
        for (column, value) in record.iter().enumerate().skip(1) {
            let number = match column {
                1 | 2 => value.parse::<u64>().ok().map(|n| n.to_string()),
                3 => {
                    let ratio = match value.strip_suffix('%') {
                        Some(percent) => format!("{}e-2", percent.trim()).parse::<f64>(),
                        None => value.parse::<f64>(),
                    };
                    ratio
                        .ok()
                        .filter(|v| (0.0..=1.0).contains(v))
                        .map(|v| v.to_string())
                }
                _ => value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(|v| v.to_string()),
            };
            values.push(
                number.with_context(|| {
                    format!("Invalid {} in Pages.csv row {row}.", names[column])
                })?,
            );
        }
        rows.push(Observation {
            row,
            input: input.into(),
            values,
            outcome: Outcome::Unmatched,
        });
    }
    ensure!(
        !rows.is_empty(),
        "Pages.csv contains no pages. Export a period with data."
    );
    Ok(page_metrics(rows))
}

fn analytics(
    store: &Store,
    audit: &str,
    property: &str,
    start: &str,
    end: &str,
    data: Value,
) -> Result<Value> {
    let snapshot = analytics_snapshot(property, start, end, data)?;
    let id = snapshot
        .batch
        .save(
            store,
            audit,
            &snapshot.source,
            end,
            super::Scope::Property(property),
        )?
        .context("Saved crawl not found.")?;
    Ok(json!({"batch":id}))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Queries {
    by_query: Pairs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    devices: Option<BTreeMap<String, Pairs>>,
    #[serde(default)]
    devices_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comparison: Option<Comparison>,
    pub(super) titles: BTreeMap<String, Option<String>>,
    truncated: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comparison {
    period: Period,
    totals: BTreeMap<String, Metrics>,
    previous_totals: BTreeMap<String, Metrics>,
    previous_rows: Pairs,
    truncated: bool,
}

fn totals(data: &Value) -> Result<BTreeMap<String, Metrics>> {
    let rows = data
        .as_array()
        .filter(|r| r.len() <= LIMIT)
        .context(INVALID)?;
    let mut totals = BTreeMap::new();
    for row in rows {
        let [query] = row["keys"].as_array().context(INVALID)?.as_slice() else {
            anyhow::bail!(INVALID)
        };
        let key = query
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context(INVALID)?;
        totals.entry(key.into()).or_insert(metrics(row)?);
    }
    Ok(totals)
}

type Pairs = BTreeMap<String, BTreeMap<String, Metrics>>;

#[derive(Serialize, Deserialize)]
struct Metrics {
    clicks: f64,
    impressions: f64,
    ctr: f64,
    position: f64,
}

fn metrics(item: &Value) -> Result<Metrics> {
    let number = |name: &str| item[name].as_f64().filter(|v| *v >= 0.0).context(INVALID);
    let ctr = number("ctr")?;
    ensure!(ctr <= 1.0, INVALID);
    Ok(Metrics {
        clicks: number("clicks")?,
        impressions: number("impressions")?,
        ctr,
        position: number("position")?,
    })
}

fn read_pairs(
    property: &str,
    data: &Value,
    by_device: bool,
    mut insert: impl FnMut(&str, &str, String, Metrics),
) -> Result<bool> {
    let rows = data
        .as_array()
        .filter(|r| r.len() <= LIMIT)
        .context(INVALID)?;
    for row in rows {
        let [query, page, rest @ ..] = row["keys"].as_array().context(INVALID)?.as_slice() else {
            anyhow::bail!(INVALID);
        };
        let device = match rest {
            [] => "",
            [Value::Null] if by_device => "",
            [Value::String(name)] if by_device => name.as_str().trim(),
            _ => anyhow::bail!(INVALID),
        };
        let query = query
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context(INVALID)?;
        let page = page.as_str().context(INVALID)?;
        ensure!(contains(property, page), INVALID);
        let page = super::input_url(page).map_err(|_| anyhow::anyhow!(INVALID))?;
        let values = metrics(row)?;
        if values.impressions > 0.0 {
            // Search Analytics already aggregates each pair over the full period.
            // Repeated rows across pagination must never inflate the comparison.
            insert(device, query, page, values);
        }
    }
    Ok(rows.len() == LIMIT)
}

fn pairs(property: &str, data: &Value) -> Result<(Pairs, bool)> {
    let mut by_query = Pairs::new();
    let truncated = read_pairs(property, data, false, |_, query, page, values| {
        by_query
            .entry(query.into())
            .or_default()
            .entry(page)
            .or_insert(values);
    })?;
    Ok((by_query, truncated))
}

fn queries(property: &str, data: &Value) -> Result<Queries> {
    let (by_query, truncated) = pairs(property, &data["queryRows"])?;
    let comparison = if let Some(period) = data.get("period") {
        let (previous_rows, partial) = pairs(property, &data["previousRows"])?;
        Some(Comparison {
            period: serde_json::from_value(period.clone())?,
            totals: totals(&data["totals"])?,
            previous_totals: totals(&data["previousTotals"])?,
            previous_rows,
            truncated: partial
                || ["totals", "previousTotals"]
                    .iter()
                    .any(|key| data[key].as_array().is_some_and(|rows| rows.len() == LIMIT)),
        })
    } else {
        None
    };
    let mut devices_truncated = false;
    let devices = if let Some(rows) = data.get("deviceRows") {
        let mut groups = BTreeMap::<String, Pairs>::new();
        devices_truncated = read_pairs(property, rows, true, |device, query, page, values| {
            groups
                .entry(device.into())
                .or_default()
                .entry(query.into())
                .or_default()
                .entry(page)
                .or_insert(values);
        })?;
        Some(groups)
    } else {
        None
    };
    let titles = by_query
        .values()
        .flat_map(|pages| pages.keys().map(|url| (url.clone(), None)))
        .collect();
    Ok(Queries {
        by_query,
        titles,
        truncated,
        devices,
        devices_truncated,
        comparison,
    })
}

/// Search one query at a time. Finish the page scan before opening the edge
/// cursor because the live inventory shares a single SQLite connection.
pub(crate) fn link_passages(
    source: &super::Source<'_>,
    destination: &str,
    phrase: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Value> {
    let phrase = phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(
        !phrase.is_empty() && phrase.chars().count() <= 512,
        "Choose a search query up to 512 characters."
    );
    let mut eligible = false;
    source.related("url", destination, |page| {
        eligible = page["indexability"] == "indexable";
        Ok(())
    })?;
    if !eligible {
        return Ok(json!({"eligible":false}));
    }
    let pattern = regex::RegexBuilder::new(&regex::escape(&phrase))
        .case_insensitive(true)
        .build()?;
    let mut matches = BTreeMap::new();
    let mut sampled = 0;
    let mut truncated = false;
    source.visit("rows", |page| {
        ensure!(!cancelled(), "Search analysis cancelled.");
        let Some(url) = page["url"].as_str() else { return Ok(()) };
        let text = &page["analysisText"];
        if truncated || url == destination || page["indexability"] != "indexable"
            || text["bodyMethod"] != "visible-blocks" {
            return Ok(());
        }
        let Some(body) = text["body"].as_str().filter(|s| !s.trim().is_empty()) else {
            return Ok(());
        };
        sampled += 1;
        // Match whole words, including scripts without spaces between words.
        use unicode_segmentation::UnicodeSegmentation;
        let mut boundaries = body.split_word_bound_indices().map(|(i, _)| i).chain([body.len()]).peekable();
        let mut at_boundary = |pos| {
            while boundaries.peek().is_some_and(|&i| i < pos) { boundaries.next(); }
            boundaries.peek() == Some(&pos)
        };
        for hit in pattern.find_iter(body) {
            if !at_boundary(hit.start()) || !at_boundary(hit.end()) { continue; }
            if matches.len() == 100 {
                truncated = true;
                break;
            }
            let start = body.ceil_char_boundary(hit.start().saturating_sub(120));
            let end = body.floor_char_boundary((hit.end() + 120).min(body.len()));
            matches.insert(url.to_owned(), json!({
                "before":&body[start..hit.start()], "anchor":hit.as_str(), "after":&body[hit.end()..end],
                "linked":false, "partial":text["bodyLimited"] != false
            }));
            break;
        }
        Ok(())
    })?;
    if !matches.is_empty() {
        source.related("targetUrl", destination, |edge| {
            ensure!(!cancelled(), "Search analysis cancelled.");
            if let Some(item) = edge["sourceUrl"]
                .as_str()
                .and_then(|url| matches.get_mut(url))
            {
                item["linked"] = json!(true);
            }
            Ok(())
        })?;
    }
    Ok(json!({"eligible":true, "matches":matches,"sampled":sampled,"truncated":truncated}))
}

fn analytics_snapshot(property: &str, start: &str, end: &str, data: Value) -> Result<Snapshot> {
    let mut rows = Vec::new();
    if let Some(items) = data.get("rows") {
        let items = items
            .as_array()
            .filter(|r| r.len() <= LIMIT)
            .context(INVALID)?;
        for (index, item) in items.iter().enumerate() {
            let input = item["keys"][0].as_str().context(INVALID)?;
            ensure!(contains(property, input), INVALID);
            let m = metrics(item)?;
            let values = [m.clicks, m.impressions, m.ctr, m.position]
                .map(|v| v.to_string())
                .into();
            rows.push(Observation {
                row: index + 1,
                input: input.into(),
                values,
                outcome: Outcome::Unmatched,
            });
        }
    }
    let mut batch = page_metrics(rows);
    batch.queries = data
        .get("queryRows")
        .map(|_| queries(property, &data))
        .transpose()?;
    let source = format!("Search Console · {property} · {start} – {end} PT · Web (final)");
    Ok(Snapshot {
        batch,
        source,
        date: end.into(),
        property: Some(property.into()),
    })
}

fn inspection_preview(
    store: &Store,
    audit: &str,
    property: &str,
    urls: Vec<String>,
) -> Result<Value> {
    ensure!(urls.len() <= 100, "Select up to 100 URLs.");
    let inventory = store
        .inventory_source(audit, false)?
        .context("Saved crawl not found.")?;
    let mut pages = BTreeMap::new();
    let mut excluded = Vec::new();
    for url in urls.into_iter().collect::<std::collections::BTreeSet<_>>() {
        let mut count = 0;
        if contains(property, &url) && !url.contains('#') {
            inventory.related("url", &url, |_| {
                count += 1;
                Ok(())
            })?;
        }
        if count == 1 {
            pages.insert(url, Value::Null);
        } else {
            excluded.push(url);
        }
    }
    let db = store.connection()?;
    let mut saved = db.prepare(
        "SELECT data FROM url_evidence_imports WHERE audit_id=? AND source=? ORDER BY id DESC",
    )?;
    let source = format!("URL Inspection · Google index snapshot · {property}");
    let mut cursor = saved.query([audit, &source])?;
    let mut pending = pages.len();
    while pending > 0 {
        let Some(row) = cursor.next()? else { break };
        let batch: Batch = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        for observation in batch.rows {
            if let Some(slot) = pages.get_mut(&observation.input)
                && slot.is_null()
            {
                *slot = json!(observation.values);
                pending -= 1;
            }
        }
    }
    Ok(json!({"pages":pages,"excluded":excluded,"requests":pending}))
}

fn inspection_request(
    token: &str,
    property: &str,
    url: &str,
    store: &Store,
    audit: &str,
) -> Result<(Page, RequestBuilder)> {
    ensure!(
        contains(property, url) && !url.contains('#'),
        "Choose a URL within the selected property."
    );
    let inventory = store
        .inventory_source(audit, false)?
        .context("Saved crawl not found.")?;
    let mut selected = None;
    inventory.related("url", url, |record| {
        ensure!(
            selected.is_none(),
            "This URL is ambiguous in the saved crawl."
        );
        selected = Some(Page::from_record(record));
        Ok(())
    })?;
    let page = selected.context("Select an exact URL from the saved crawl.")?;
    let request = client()?
        .post("https://searchconsole.googleapis.com/v1/urlInspection/index:inspect")
        .bearer_auth(token)
        .json(&json!({"inspectionUrl":url,"siteUrl":property,"languageCode":"en-US"}));
    Ok((page, request))
}

fn inspection(
    store: &Store,
    audit: &str,
    property: &str,
    page: Page,
    data: Value,
    retain_unavailable: bool,
) -> Result<Value> {
    let status = &data["inspectionResult"]["indexStatusResult"];
    let field = |key: &str| status[key].as_str().filter(|s| !s.is_empty());
    let verdict = field("verdict").filter(|s| *s != "VERDICT_UNSPECIFIED");
    let coverage = field("coverageState");
    let indexing = field("indexingState").filter(|s| *s != "INDEXING_STATE_UNSPECIFIED");
    let unavailable = verdict.or(coverage).or(indexing).is_none();
    ensure!(
        !unavailable || (retain_unavailable && data["inspectionResult"].is_object()),
        "Google has no index status available for this URL."
    );
    let canonical = field("googleCanonical").filter(|s| crate::context::validate_url(s).is_ok());
    let last_crawl = field("lastCrawlTime").filter(|s| s.parse::<jiff::Timestamp>().is_ok());
    let lookup = crate::engine::now();
    let values = [
        verdict,
        coverage,
        indexing,
        canonical,
        last_crawl,
        Some(lookup.as_str()),
    ]
    .map(|v| v.unwrap_or("Unavailable").to_owned());
    let batch = Batch {
        queries: None,
        fields: [
            "Google verdict",
            "Coverage",
            "Indexing state",
            "Google-selected canonical",
            "Last Google crawl",
            "Lookup time (UTC)",
        ].map(String::from).into(),
        rows: vec![Observation {
            row: 1,
            input: page.url.clone(),
            values: values.into(),
            outcome: Outcome::Matched(page),
        }],
        note: Some("Google URL Inspection shows Google's recorded index data. This lookup does not run a live test. Unavailable fields were not reported.".into()),
    };
    let source = format!("URL Inspection · Google index snapshot · {property}");
    let id = batch.insert(&store.connection()?, audit, &source, &lookup[..10])?;
    Ok(json!({"batch":id,"values":batch.rows[0].values,"unavailable":unavailable}))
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
                {"url":"https://example.test/a","status":200,"indexability":"indexable","title":"Page A"},
                {"url":"https://example.test/b","status":404,"title":"Page B"},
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
            SCOPE,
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
        assert!(session.authorize(data.clone(), SCOPE).is_err());
        data["scope"] = json!(SCOPE);
        session.authorize(data, SCOPE)?;
        let (_tmp, store, id) = fixture()?;
        let status = session.run(Action::Status, 4444, &store, &id, &|| false)?;
        assert_eq!(status, json!({"connected":true,"properties":[]}));
        assert!(
            session
                .run(
                    Action::Analytics(test_request("sc-domain:example.test")),
                    4444,
                    &store,
                    &id,
                    &|| false
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn large_analytics_resumes_at_raw_offsets_across_budgets_and_quota() -> Result<()> {
        let mut request = test_request("sc-domain:example.test");
        request.request_limit = Some(6);
        request.include_queries = true;
        let mut pending = None;
        let mut calls = Vec::new();
        let mut fetch = |_: &str, _: &str, dimensions: &[&str], offset| {
            calls.push((dimensions.len(), offset));
            if calls.len() == 9 {
                anyhow::bail!("Quota reached");
            }
            Ok(if dimensions.len() == 2 {
                json!({})
            } else {
                json!({"rows":vec![json!({"keys":["https://example.test/"]}); if offset == 11000 { 1 } else { PAGE_SIZE }]})
            })
        };
        for reason in ["limit reached", "Quota reached"] {
            assert!(
                request
                    .collect(&mut pending, &|| false, &mut fetch)
                    .unwrap_err()
                    .to_string()
                    .contains(reason)
            );
        }
        request.request_limit = Some(10);
        let result = request.collect(&mut pending, &|| false, &mut fetch)?;
        assert_eq!(result["rows"].as_array().unwrap().len(), 11001);
        assert!(pending.is_none());
        assert_eq!(
            calls[8..],
            [
                (1, 8000),
                (1, 8000),
                (1, 9000),
                (1, 10000),
                (1, 11000),
                (2, 0)
            ]
        );
        Ok(())
    }

    fn test_request(property: &str) -> Analytics {
        serde_json::from_value(json!({"property":property,"start":"2026-01-01","end":"2026-01-31"}))
            .unwrap()
    }

    #[test]
    fn audit_preflight_rejects_unknown_properties_unrelated_sites_and_expired_sessions() {
        let property = "sc-domain:example.test";
        let mut session = Session::Connected {
            token: "private".into(),
            expires: Instant::now() + Duration::from_secs(60),
            properties: vec![property.into()],
            pending: None,
        };
        let mut request = |url, site| {
            session
                .performance(url, test_request(site), &|| false)
                .err()
                .unwrap()
                .to_string()
        };
        assert!(request("https://example.test/", "https://example.test/").contains("verified"));
        assert!(request("https://another.test/", property).contains("covers"));
        if let Session::Connected { expires, .. } = &mut session {
            *expires = Instant::now();
        }
        assert!(
            session
                .performance("https://example.test/", test_request(property), &|| false)
                .is_err()
        );
        assert!(matches!(session, Session::Disconnected));
        assert!(Snapshot::csv(&"a".repeat(CSV_BYTES + 1)).is_err());
        assert!(
            serde_json::from_value::<Input>(
                json!({"method":"csv","input":"text","token":"secret"})
            )
            .is_err()
        );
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
        assert!(
            analytics_request(
                "private",
                &sites[0],
                "2026-02-29",
                "2026-03-01",
                PAGE_SIZE,
                &["page"]
            )
            .is_err()
        );
        assert!(
            analytics_request(
                "private",
                &sites[0],
                "2026-02-28",
                "2026-02-01",
                PAGE_SIZE,
                &["page"]
            )
            .is_err()
        );
        let request = analytics_request(
            "private",
            &sites[0],
            "2026-02-01",
            "2026-02-28",
            PAGE_SIZE,
            &["page"],
        )?
        .build()?;
        assert_eq!(
            request.url().as_str(),
            "https://www.googleapis.com/webmasters/v3/sites/https:%2F%2Fexample.test%2Fblog%2F/searchAnalytics/query"
        );
        let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap())?;
        assert_eq!(body["dimensions"], json!(["page"]));
        assert_eq!(body["rowLimit"], PAGE_SIZE);
        assert_eq!(body["startRow"], PAGE_SIZE);
        assert!(!body.to_string().contains("private"));
        Ok(())
    }

    #[test]
    fn query_pairs_are_scoped_distinct_and_separate_from_page_totals() -> Result<()> {
        let (_tmp, store, id) = fixture()?;
        let original = store.report(&id)?;
        let property = "sc-domain:example.test";
        let a = "https://example.test/a";
        let b = "https://example.test/b";
        let c = "https://example.test/outside-crawl";
        let pair = |query: &str, page: &str| {
            json!({
                "keys":[query, page],"clicks":2,"impressions":10,"ctr":0.2,"position":3.5
            })
        };
        let mut zero = pair("solo", b);
        zero["impressions"] = json!(0);
        zero["clicks"] = json!(0);
        zero["ctr"] = json!(0);
        let data = json!({
            "rows":[{"keys":[a],"clicks":7,"impressions":100,"ctr":0.07,"position":4}],
            "queryRows":[pair("عبارت",a),pair("عبارت",b),pair("عبارت",a),
                pair("solo",a),pair("solo","https://example.test/a#anchor"),zero,
                pair("other",a),pair("other",c)]
        });
        analytics(&store, &id, property, "2026-01-01", "2026-01-31", data)?;
        let saved = saved_results(&store, &id)?;
        let performance = &saved["performance"];
        assert!(
            performance["source"]
                .as_str()
                .unwrap()
                .contains("2026-01-01 – 2026-01-31 PT")
        );
        assert_eq!(performance["rows"][0][6], "7");
        let queries = &performance["queries"];
        assert_eq!(queries["truncated"], false);
        assert_eq!(queries["titles"][a], "Page A");
        assert_eq!(queries["titles"][b], "Page B");
        assert!(queries["titles"][c].is_null());
        let by_query = &queries["byQuery"];
        assert_eq!(by_query["عبارت"].as_object().unwrap().len(), 2);
        assert_eq!(
            by_query["عبارت"][a],
            json!({"clicks":2.0,"impressions":10.0,"ctr":0.2,"position":3.5})
        );
        assert_eq!(by_query["solo"].as_object().unwrap().len(), 1);
        assert!(by_query["other"][c].is_object());
        assert_eq!(original, store.report(&id)?);
        for bad in [
            pair("query", "https://other.test/x"),
            pair("", a),
            json!({"keys":["q",a,"DESKTOP"],"clicks":2,"impressions":10,"ctr":0.2,"position":1}),
            json!({"keys":[a]}),
        ] {
            assert!(
                analytics(
                    &store,
                    &id,
                    property,
                    "2026-01-01",
                    "2026-01-31",
                    json!({"rows":[],"queryRows":[bad]})
                )
                .is_err()
            );
        }
        assert_eq!(saved_results(&store, &id)?, saved);
        let regular = analytics_snapshot(property, "2026-01-01", "2026-01-31", json!({"rows":[]}))?;
        assert!(regular.results()["performance"].get("queries").is_none());
        Ok(())
    }

    #[test]
    fn internal_links_use_recorded_words_and_separate_known_links() -> Result<()> {
        let target = "https://example.test/a";
        let a = "https://example.test/b";
        let b = "https://example.test/c";
        let page = |url: &str, body: &str| {
            json!({"url":url,"indexability":"indexable",
            "analysisText":{"body":body,"bodyMethod":"visible-blocks","bodyLimited":true}})
        };
        let inventory = json!({
            "rows":[page(target, "deep links"), page(a, "deep linksmith. See Deep Links or deep links."),
                page(b, "درباره deep links و购买指南"), page("https://example.test/d", "deep linksmith"),
                {"url":"https://example.test/e","indexability":"indexable","title":"Deep links"}],
            "links":[{"sourceUrl":b,"targetUrl":target,"linkType":"nofollow"},
                     {"sourceUrl":b,"targetUrl":target,"linkType":"follow"}]
        });
        let source = super::super::Source::borrowed(&inventory).unwrap();
        let data = link_passages(&source, target, "deep  links", &|| false)?;
        let hits = &data["matches"];
        assert_eq!(hits.as_object().unwrap().len(), 2);
        assert_eq!(hits[a]["anchor"], "Deep Links");
        assert_eq!(hits[a]["before"], "deep linksmith. See ");
        assert_eq!(hits[a]["linked"], false);
        assert_eq!(hits[a]["partial"], true);
        assert_eq!(hits[b]["linked"], true);
        assert_eq!(
            link_passages(&source, target, "购买", &|| false)?["matches"][b]["anchor"],
            "购买"
        );
        assert_eq!(
            link_passages(&source, "https://other.test/", "deep links", &|| false)?["eligible"],
            false
        );
        assert!(
            link_passages(&source, target, ".*", &|| false)?["matches"]
                .as_object()
                .unwrap()
                .is_empty()
        );
        assert!(link_passages(&source, target, "deep links", &|| true).is_err());
        Ok(())
    }

    #[test]
    fn breakdowns_keep_device_unknowns_and_property_totals_separate() -> Result<()> {
        let (_tmp, store, id) = fixture()?;
        let site = "sc-domain:example.test";
        let url = "https://example.test/a";
        let row = |keys: Value, clicks: u64| json!({"keys":keys,"clicks":clicks,"impressions":10,"ctr":clicks as f64/10.,"position":5});
        let period = json!({"start":"2025-12-01","end":"2025-12-31"});
        let data = json!({
            "rows":[row(json!([url]), 5)],
            "queryRows":[row(json!(["q",url]), 4)],
            "deviceRows":[row(json!(["q",url,"MOBILE"]),1),row(json!(["q",url,"DESKTOP"]),2),row(json!(["q",url]),1)],
            "period":period,
            "previousRows":[row(json!(["q",url]), 0)],
            "totals":[row(json!(["q"]),3)],
            "previousTotals":[row(json!(["q"]),0)]
        });
        analytics(&store, &id, site, "2026-01-01", "2026-01-31", data)?;
        let saved = saved_results(&store, &id)?;
        let q = &saved["performance"]["queries"];
        assert_eq!(q["devices"][""]["q"][url]["clicks"], 1.0);
        assert_eq!(q["devices"]["DESKTOP"]["q"][url]["clicks"], 2.0);
        assert_eq!(q["byQuery"]["q"][url]["clicks"], 4.0);
        assert_eq!(q["comparison"]["totals"]["q"]["clicks"], 3.0);
        assert_eq!(q["comparison"]["previousTotals"]["q"]["clicks"], 0.0);
        assert_eq!(q["comparison"]["period"], period);
        assert_eq!(q["comparison"]["previousRows"]["q"][url]["clicks"], 0.0);
        let input = json!({"method":"google","property":site,"start":"2026-01-01","end":"2026-01-31",
            "includeQueries":true,"includeDevices":true,"compare":period});
        let Input::Google(mut request) = serde_json::from_value(input)? else {
            unreachable!()
        };
        assert!(request.include_devices && request.include_queries);
        request.compare.as_mut().unwrap().end = request.start.clone();
        assert!(
            request
                .fetch("token", &mut None, &|| false)
                .unwrap_err()
                .to_string()
                .contains("non-overlapping")
        );
        for (dimensions, aggregation) in [
            (vec!["query"], "byProperty"),
            (vec!["query", "page", "device"], "byPage"),
        ] {
            let req = analytics_request("token", site, "2026-01-01", "2026-01-31", 0, &dimensions)?
                .build()?;
            let payload: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap())?;
            assert_eq!(payload["aggregationType"], aggregation);
            assert_eq!(payload["dimensions"], json!(dimensions));
        }
        Ok(())
    }

    #[test]
    fn query_request_keeps_the_selected_period_and_limits() -> Result<()> {
        let request = analytics_request(
            "token",
            "sc-domain:example.test",
            "2026-01-01",
            "2026-01-31",
            PAGE_SIZE,
            &["query", "page"],
        )?
        .build()?;
        let body: Value = serde_json::from_slice(request.body().unwrap().as_bytes().unwrap())?;
        assert_eq!(
            body,
            json!({"startDate":"2026-01-01","endDate":"2026-01-31",
            "dimensions":["query","page"],"type":"web","aggregationType":"byPage","dataState":"final",
            "rowLimit":PAGE_SIZE,"startRow":PAGE_SIZE})
        );
        let pair = json!({"keys":["q","https://example.test/"],"clicks":1,"impressions":2,"ctr":0.5,"position":1});
        let data = queries(
            "sc-domain:example.test",
            &json!({"queryRows":vec![pair; LIMIT]}),
        )?;
        assert!(data.truncated);
        assert_eq!(data.by_query["q"].len(), 1);
        Ok(())
    }

    #[test]
    fn analytics_pagination_keeps_one_batch_and_aborts_on_interrupt() -> Result<()> {
        let (_tmp, store, id) = fixture()?;
        let row = json!({"keys":["https://example.test/a"],"clicks":2,"impressions":5,"ctr":0.4,"position":1});
        let full = json!({"rows":vec![row; PAGE_SIZE]});
        let interrupted = std::cell::Cell::new(false);
        let aborted = fetch_pages(&mut Vec::new(), &|| interrupted.get(), |offset| {
            assert_eq!(offset, 0);
            interrupted.set(true);
            Ok(full.clone())
        })
        .unwrap_err();
        assert!(aborted.to_string().contains("cancelled"));
        let mut offsets = Vec::new();
        let mut rows = Vec::new();
        fetch_pages(&mut rows, &|| false, |offset| {
            offsets.push(offset);
            Ok(if offset == 2 * PAGE_SIZE {
                json!({})
            } else {
                full.clone()
            })
        })?;
        let data = json!({"rows":rows});
        assert_eq!(offsets, [0, PAGE_SIZE, 2 * PAGE_SIZE]);
        analytics(
            &store,
            &id,
            "sc-domain:example.test",
            "2026-01-01",
            "2026-01-31",
            data,
        )?;
        let view = View::load(&store, &id, None, None, "", "")?.unwrap();
        assert_eq!(view.counts["matched"], 1);
        assert_eq!(view.counts["duplicate"], 2 * PAGE_SIZE - 1);
        assert_eq!(view.rows[0][6], "2");
        for status in [StatusCode::TOO_MANY_REQUESTS, StatusCode::REQUEST_TIMEOUT] {
            let error = fetch_pages(&mut Vec::new(), &|| false, |offset| {
                if offset == 0 {
                    Ok(full.clone())
                } else {
                    Err(anyhow::Error::msg(status))
                }
            })
            .unwrap_err();
            assert_eq!(error.downcast_ref::<StatusCode>(), Some(&status));
            assert!(error.to_string().contains("No partial data saved"));
        }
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
    fn pages_csv_matches_locally_and_uses_the_same_units_as_the_api() -> Result<()> {
        let (_tmp, store, id) = fixture()?;
        let original = store.report(&id)?;
        let import: crate::explorer::evidence::Import = serde_json::from_value(json!({
            "format":"search-console", "input":concat!(
                "\u{feff}Top pages,Clicks,Impressions,CTR,Position\r\n",
                "https://example.test/a,3,40,7.5%,4.3\r\n",
                "\"https://example.test/a,b\",0,3,0%,12\r\n",
                "https://example.test/a,2,4,0.5,8\r\n")
        }))?;
        import.save(&store, &id, import.parse()?)?;
        let view = View::load(&store, &id, None, None, "", "")?.unwrap();
        assert_eq!(view.rows[0][6..], ["3", "40", "0.075", "4.3"]);
        assert_eq!(view.rows[1][0], "unmatched");
        assert_eq!(view.rows[1][5], "https://example.test/a,b");
        assert_eq!(view.rows[2][0], "duplicate");
        let note = view.note.as_deref().unwrap();
        assert!(note.contains("3 rows · 1 matched · 1 unmatched · 1 duplicate."));
        assert!(note.contains("Only the first match"));
        assert_eq!(view.counts["missing"], 2);
        assert!(view.imports[0].source.contains("Pages.csv"));
        let result = saved_results(&store, &id)?;
        assert_eq!(result["performance"]["rows"], json!(view.rows));
        assert!(result.get("inspection").is_none());
        assert_eq!(store.report(&id)?, original);
        Ok(())
    }

    #[test]
    fn pages_csv_rejects_wrong_files_bad_metrics_and_excess_rows() {
        let header = "Top pages,Clicks,Impressions,CTR,Position\n";
        let row = "https://example.test/a,1,4,25%,1.3\n";
        assert!(pages_csv(&header.replace("pages", "queries")).is_err());
        assert!(pages_csv(header).is_err());
        for bad in [
            "user:secret@example.test,1,4,25%,1",
            "https://example.test/a,1,4,101%,1",
            "https://example.test/b,1,4,25%,NaN",
            "https://example.test/b,1,4,25%",
        ] {
            let error = pages_csv(&format!("{header}{row}{bad}")).err().unwrap();
            assert!(error.to_string().contains("row 3"));
            assert!(!error.to_string().contains("secret"));
        }
        assert!(pages_csv(&format!("{header}{}", row.repeat(CSV_LIMIT))).is_ok());
        assert!(pages_csv(&format!("{header}{}", row.repeat(CSV_LIMIT + 1))).is_err());
    }

    #[test]
    fn inspection_requires_one_exact_in_scope_url_and_stores_only_index_fields() -> Result<()> {
        let (_tmp, store, id) = fixture()?;
        let original = store.report(&id)?;
        let property = "sc-domain:example.test";
        let request = |url| inspection_request("access-token", property, url, &store, &id);
        for invalid in [
            "https://other.test/c",
            "https://example.test/not-crawled",
            "https://example.test/a#private",
            "https://example.test/a?token=x",
        ] {
            assert!(request(invalid).is_err());
        }
        let (page, builder) = request("https://example.test/a")?;
        let http = builder.build()?;
        assert_eq!(
            http.url().as_str(),
            "https://searchconsole.googleapis.com/v1/urlInspection/index:inspect"
        );
        let body: Value = serde_json::from_slice(http.body().unwrap().as_bytes().unwrap())?;
        assert_eq!(
            body,
            json!({"inspectionUrl":page.url,"siteUrl":property,"languageCode":"en-US"})
        );
        let save = |status| {
            inspection(
                &store,
                &id,
                property,
                page.clone(),
                json!({"inspectionResult":{"indexStatusResult":status,"inspectionResultLink":"ignored-secret"}}),
                false,
            )
        };
        assert!(save(json!({})).is_err());
        save(
            json!({"verdict":"PASS","coverageState":"Indexed","indexingState":"INDEXING_ALLOWED",
            "googleCanonical":"https://example.test/primary","lastCrawlTime":"2026-01-02T03:04:05Z"}),
        )?;
        let v = View::load(&store, &id, None, None, "", "")?.unwrap();
        assert_eq!(
            v.rows[0][6..11],
            [
                "PASS",
                "Indexed",
                "INDEXING_ALLOWED",
                "https://example.test/primary",
                "2026-01-02T03:04:05Z"
            ]
        );
        assert!(v.rows[0][11].parse::<jiff::Timestamp>().is_ok());
        assert!(v.note.as_ref().unwrap().contains("live test"));
        let csv = String::from_utf8(v.csv()?)?;
        assert!(!csv.contains("ignored-secret") && !csv.contains("access-token"));
        save(json!({"verdict":"NEUTRAL","coverageState":"URL is unknown to Google"}))?;
        let v = View::load(&store, &id, None, None, "", "")?.unwrap();
        assert_eq!(v.rows[0][9..11], ["Unavailable", "Unavailable"]);
        assert_eq!(
            saved_results(&store, &id)?["inspection"]["rows"][0][6],
            "NEUTRAL"
        );
        assert_eq!(v.imports.len(), 2);
        let a = "https://example.test/a";
        let b = "https://example.test/b";
        let outside = "https://other.test/c";
        let preview = inspection_preview(
            &store,
            &id,
            property,
            [a, b, a, outside, outside].map(String::from).into(),
        )?;
        assert_eq!(preview["requests"], 1);
        assert_eq!(preview["pages"][a][0], "NEUTRAL");
        assert!(preview["pages"][b].is_null());
        assert_eq!(preview["excluded"], json!([outside]));
        assert!(inspection_preview(&store, &id, property, vec![a.into(); 101]).is_err());
        let (other, _) = request(b)?;
        let result = inspection(
            &store,
            &id,
            property,
            other,
            json!({"inspectionResult":{}}),
            true,
        )?;
        assert_eq!(result["unavailable"], true);
        let next = inspection_preview(&store, &id, property, vec![a.into(), b.into()])?;
        assert_eq!(next["requests"], 0);
        assert_eq!(next["pages"][b][0], "Unavailable");
        assert!(
            next["pages"][b][5]
                .as_str()
                .unwrap()
                .parse::<jiff::Timestamp>()
                .is_ok()
        );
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
        assert_eq!(
            decode(429, b"").unwrap_err().downcast_ref::<StatusCode>(),
            Some(&StatusCode::TOO_MANY_REQUESTS)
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
