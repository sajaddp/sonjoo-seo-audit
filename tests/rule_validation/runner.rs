use crate::{
    model::{
        Case, Category, Input, Mode, TlsFixture, TLS_KEY, TLS_LEAF, TLS_OTHER_IP_LEAF, TLS_ROOT,
        TLS_UTC_LEAF,
    },
    network_support::{Response, Server},
    suite::{asset_path, command_version, input_for, inventory, write_report},
};
use anyhow::{bail, ensure, Context as _, Result};
use serde_json::{json, Value};
use sonjoo::{
    browser::{self, BrowserOptions, BrowserSession},
    config::{default_config, merge_configs},
    context::{Context, FetchedPage, Fetcher},
    engine::{
        analyze_contexts_configured, audit_configured, collect_pages_configured, AuditOptions,
        Collected,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    time::Duration,
};
use url::Url;

struct Scenario<'a> {
    case: &'a Case,
    input: &'a Input,
    category: &'a str,
}

pub fn execute(mode: Mode) -> Result<()> {
    let suite = inventory()?;
    let cases = suite
        .categories
        .iter()
        .flat_map(|category| {
            category
                .cases
                .iter()
                .filter(move |case| case.mode == mode)
                .map(move |case| scenario(case, category))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut session = None;
    let mut browser_version = None;
    let mut results = Vec::with_capacity(cases.len());
    if mode == Mode::Browser && !cases.is_empty() {
        let browser = open_browser();
        match browser {
            Ok((version, opened)) => {
                browser_version = Some(version);
                session = Some(opened);
            }
            Err(error) => {
                for scenario in &cases {
                    results.push(record(
                        scenario,
                        "skipped",
                        Value::Null,
                        vec![format!("Chromium unavailable: {error:#}")],
                        Value::Null,
                    ));
                }
            }
        }
    }
    if results.is_empty() {
        for group in batches(mode, cases) {
            run_batch(&group, mode, session.as_ref(), &mut results);
        }
    }
    results.sort_by(|a, b| a["case_id"].as_str().cmp(&b["case_id"].as_str()));
    write_report(
        mode.name(),
        &json!({
            "metadata":suite.metadata,"mode":mode,"browser_version":browser_version,"results":results,
        }),
    )?;
    let bad = results
        .iter()
        .filter(|row| row["outcome"] != "passed")
        .collect::<Vec<_>>();
    if !bad.is_empty() {
        for result in &bad {
            eprintln!(
                "{} [{}]: {}",
                result["case_id"].as_str().unwrap(),
                result["outcome"].as_str().unwrap(),
                result["diagnostics"]
            );
        }
        bail!(
            "{} of {} {} validation cases failed or did not execute",
            bad.len(),
            results.len(),
            mode.name()
        );
    }
    Ok(())
}

fn scenario<'a>(case: &'a Case, category: &'a Category) -> Result<Scenario<'a>> {
    Ok(Scenario {
        case,
        input: input_for(case, category)?,
        category: &category.category,
    })
}

fn open_browser() -> Result<(String, BrowserSession)> {
    let path = browser::discover_executable()?;
    let version = command_version(Command::new(&path).arg("--version"))?;
    ensure!(!version.is_empty(), "Chromium version output is empty");
    let browser = BrowserSession::new(
        &BrowserOptions {
            executable: Some(path),
            timeout_ms: 8_000,
            ..Default::default()
        },
        Arc::new(AtomicBool::new(false)),
    )?;
    Ok((version, browser))
}

fn batches(mode: Mode, cases: Vec<Scenario<'_>>) -> Vec<Vec<Scenario<'_>>> {
    let mut groups: Vec<Vec<Scenario<'_>>> = Vec::new();
    for next in cases {
        let isolated = |case: &Case| {
            case.control.is_some()
                || !case.expected.requests.is_empty()
                || !case.expected.report.is_empty()
        };
        let existing = (mode == Mode::Browser && !isolated(next.case))
            .then(|| {
                groups.iter_mut().find(|group| {
                    let base = &group[0];
                    !isolated(base.case)
                        && base.input == next.input
                        && base.case.config == next.case.config
                        && base.case.options == next.case.options
                })
            })
            .flatten();
        match existing {
            Some(group) => group.push(next),
            None => groups.push(vec![next]),
        }
    }
    groups
}

fn run_batch(
    group: &[Scenario<'_>],
    mode: Mode,
    browser: Option<&BrowserSession>,
    results: &mut Vec<Value>,
) {
    let primary = &group[0];
    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if mode == Mode::Context {
            run_context(primary)
        } else {
            run_network(group, mode, browser)
        }
    }));
    let error = match output {
        Ok(Ok(output)) => {
            results.extend(group.iter().map(|item| assert_case(item, &output)));
            return;
        }
        Ok(Err(error)) => format!("production audit: {error:#}"),
        Err(panic) => format!(
            "production audit panicked: {}",
            panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no panic message")
        ),
    };
    results.extend(group.iter().map(|item| {
        record(
            item,
            "failed",
            Value::Null,
            vec![error.clone()],
            Value::Null,
        )
    }));
}

#[derive(Clone)]
struct Location {
    origin: String,
    url: String,
    alias: Option<String>,
    www_origin: Option<String>,
    port: Option<u16>,
}

impl Location {
    fn substitute(&self, value: &str) -> String {
        let mut value = value
            .replace("{{origin}}", &self.origin)
            .replace("{{url}}", &self.url);
        if let Some(alias) = &self.alias {
            value = value.replace("{{loopback_alias}}", alias);
        }
        if let Some(port) = self.port {
            value = value.replace("{{port}}", &port.to_string());
        }
        if let Some(www) = &self.www_origin {
            value = value.replace("{{www_origin}}", www);
        }
        value
    }

    fn json(&self, value: &Value) -> Value {
        match value {
            Value::String(value) => Value::String(self.substitute(value)),
            Value::Object(values) => Value::Object(
                values
                    .iter()
                    .map(|(key, value)| (self.substitute(key), self.json(value)))
                    .collect(),
            ),
            Value::Array(values) => {
                Value::Array(values.iter().map(|value| self.json(value)).collect())
            }
            value => value.clone(),
        }
    }
}

struct Output {
    report: Value,
    location: Location,
    target_url: String,
    server: Option<Server>,
}

fn configuration(
    group: &[Scenario<'_>],
    location: &Location,
    origins: Vec<String>,
) -> Result<Value> {
    let primary = &group[0];
    let mut config = merge_configs(&default_config(), &location.json(&primary.case.config));
    let targets = group
        .iter()
        .map(|item| item.case.rule_id.as_str())
        .collect::<BTreeSet<_>>();
    config["rules"]["enable"] = json!(targets);
    // Keep cache and scheduler state local to this run, and DNS/HTTP within its fixture origin.
    config["external_links"]["cache_ttl_days"] = json!(0);
    if primary.case.config["crawler"]["discover_sitemaps"].is_null() {
        config["crawler"]["discover_sitemaps"] = json!(false);
    }
    config["crawler"]["delay_ms"] = json!(0);
    config["crawler"]["per_host_delay_ms"] = json!(0);
    config["_runtime"]["network"]["allowedOrigins"] = json!(origins);
    let aliases = [&location.alias, &location.www_origin]
        .into_iter()
        .flatten()
        .map(|alias| Ok(Url::parse(alias)?.authority().to_owned()))
        .collect::<Result<Vec<_>>>()?;
    config["_runtime"]["network"]["allowHosts"] = json!(aliases);
    Ok(config)
}

fn options(group: &[Scenario<'_>], mode: Mode, location: &Location) -> AuditOptions {
    let primary = &group[0];
    let options = &primary.case.options;
    AuditOptions {
        url: location.url.clone(),
        crawl: mode == Mode::Crawl
            || (mode == Mode::Context && !primary.input.site_pages.is_empty()),
        max_pages: options.max_pages.unwrap_or(10),
        timeout: if mode == Mode::Browser { 8_000 } else { 2_000 },
        max_duration: Some(12),
        measure_cwv: mode == Mode::Browser || options.render_requested,
        mobile: options.mobile,
        simulate_interaction: options.simulate_interaction,
        staging: options.staging,
        seed_urls: options
            .seed_routes
            .iter()
            .map(|route| format!("{}{route}", location.origin))
            .collect(),
        categories: group
            .iter()
            .map(|item| item.category.to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        save: false,
        ..AuditOptions::default()
    }
}

fn run_context(scenario: &Scenario<'_>) -> Result<Output> {
    let input = scenario.input;
    let url = Url::parse(input.url.as_deref().unwrap_or("https://example.test/"))?;
    let location = Location {
        origin: url.origin().ascii_serialization(),
        url: url.to_string(),
        alias: None,
        www_origin: None,
        port: None,
    };
    let input: Input = serde_json::from_value(location.json(&serde_json::to_value(input)?))?;
    let mut html = input.html.unwrap_or_default();
    if let Some(append) = input.append_html {
        html.push_str(&append.text.repeat(append.count));
    }
    let mut context = Context::from_page(
        FetchedPage {
            url: url.clone(),
            bytes: html.as_bytes().to_vec(),
            html,
            headers: input
                .headers
                .into_iter()
                .map(|(name, value)| (name.to_ascii_lowercase(), value))
                .collect(),
            status: input.status.unwrap_or(200),
            response_time_ms: input.response_time_ms.unwrap_or(0.),
            redirect_chain: input.redirect_chain,
        },
        Fetcher::offline(&url, 2_000),
    );
    context.robots_txt = input.robots_txt;
    context.sitemap_content = input.sitemap_content.map(Arc::from);
    context.sitemap_urls = Arc::new(input.sitemap_urls);
    context.sitemap_entries = Arc::new(input.sitemap_entries);
    context.sitemap_documents = Arc::new(input.sitemap_documents);
    context.sitemap_inventory = input.sitemap_inventory.map(Arc::new);
    context.site_pages = Arc::new(input.site_pages);
    context.rendered_html = input.rendered_html;
    context.mobile_html = input.mobile_html;
    context.assets = input.assets;
    context.cwv = input.cwv;
    context.tls_observation = input.tls_observation;
    context.coverage = input.coverage;
    context.probes = input.probes;
    context.render_diagnostics = input.render_diagnostics;
    context.now = input.now;
    if input.cookies_unavailable {
        context.cookies = None;
    } else if let Some(cookies) = input.cookies {
        context.cookies = Some(cookies);
    }
    if let Some(external) = input.external_link_check {
        context.external_link_check = Arc::new(external);
    }
    let group = std::slice::from_ref(scenario);
    let options = options(group, Mode::Context, &location);
    let mut config = configuration(group, &location, vec![])?;
    if options.crawl {
        config["_runtime"]["storedAnalysis"] = json!(true);
    }
    let report = with_deadline(|cancel| {
        analyze_contexts_configured(
            &options,
            &config,
            Collected {
                pages: vec![context],
                attempted: 1,
                ..Default::default()
            },
            cancel,
            |_| {},
        )
    })?;
    Ok(Output {
        report,
        target_url: location.url.clone(),
        location,
        server: None,
    })
}

struct RouteResponse {
    status: u16,
    head_status: Option<u16>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    accept_markdown_body: Option<Vec<u8>>,
    delay: Duration,
}

fn fixture_tls(profile: TlsFixture, leaf_override: Option<&str>) -> Result<rustls::ServerConfig> {
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    let certificate = leaf_override.unwrap_or(match profile {
        TlsFixture::Tls12Http1 => TLS_UTC_LEAF,
        _ => TLS_LEAF,
    });
    let leaf = fs::read(asset_path(certificate)?)?;
    let key = fs::read(asset_path(TLS_KEY)?)?;
    let version = match profile {
        TlsFixture::Tls12Http1 => &rustls::version::TLS12,
        TlsFixture::Tls13Http1 | TlsFixture::Tls13Http2 | TlsFixture::Tls13NoAlpn => {
            &rustls::version::TLS13
        }
    };
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[version])?
    .with_no_client_auth()
    .with_single_cert(
        vec![leaf.into()],
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
    )?;
    config.alpn_protocols = match profile {
        TlsFixture::Tls13Http2 => vec![b"h2".to_vec(), b"http/1.1".to_vec()],
        TlsFixture::Tls13NoAlpn => Vec::new(),
        _ => vec![b"http/1.1".to_vec()],
    };
    Ok(config)
}

fn run_network(
    group: &[Scenario<'_>],
    mode: Mode,
    browser: Option<&BrowserSession>,
) -> Result<Output> {
    let primary = &group[0];
    let entry = primary.input.route.as_deref().unwrap_or("/");
    type RouteTable = BTreeMap<String, RouteResponse>;
    let routes: Arc<OnceLock<(RouteTable, RouteTable)>> = Arc::new(OnceLock::new());
    let route_table = routes.clone();
    let handler = move |request: &crate::network_support::Request| {
        let (plain, www) = route_table.get().expect("route fixtures initialized");
        let is_www = request
            .headers
            .get("host")
            .is_some_and(|host| host.starts_with("www.localhost:"));
        let table = if is_www { www } else { plain };
        let Some(route) = table.get(&request.path).or_else(|| {
            table
                .iter()
                .filter(|(pattern, _)| {
                    pattern.ends_with('*') && path_matches(pattern, &request.path)
                })
                .max_by_key(|(pattern, _)| pattern.len())
                .map(|(_, result)| result)
        }) else {
            return Response::new(404, "No configured fixture at this path")
                .header("Content-Type", "text/plain");
        };
        if !route.delay.is_zero() {
            std::thread::sleep(route.delay);
        }
        if let Some(body) = route.accept_markdown_body.as_ref().filter(|_| {
            request.headers.get("accept").is_some_and(|header| {
                header.split(',').any(|value| {
                    value
                        .split(';')
                        .next()
                        .is_some_and(|media| media.trim() == "text/markdown")
                })
            })
        }) {
            let mut response = Response::new(200, body.clone())
                .header("Content-Type", "text/markdown; charset=utf-8");
            response.headers.extend(
                route
                    .headers
                    .iter()
                    .filter(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"))
                    .cloned(),
            );
            return response;
        }
        let status = if request.method == "HEAD" {
            route.head_status.unwrap_or(route.status)
        } else {
            route.status
        };
        let mut response = Response::new(status, route.body.clone());
        response.headers.clone_from(&route.headers);
        response
    };
    let server = if let Some(profile) = primary.input.tls {
        Server::new_tls(fixture_tls(profile, None)?, handler)
    } else {
        Server::new(handler)
    };
    let url = Url::parse(&server.url(entry))?;
    let port = url.port().context("fixture has no port")?;
    let localhost = format!("http://localhost:{port}");
    let (origin, alias, www_origin) = if primary.input.tls.is_some() {
        (server.base.clone(), None, None)
    } else if primary.input.www_routes.is_empty() {
        (server.base.clone(), Some(localhost), None)
    } else {
        (
            localhost,
            Some(server.base.clone()),
            Some(format!("http://www.localhost:{port}")),
        )
    };
    let location = Location {
        url: Url::parse(&format!("{origin}{entry}"))?.to_string(),
        origin,
        alias,
        www_origin,
        port: Some(port),
    };
    let load = |definitions: &BTreeMap<String, crate::model::Route>| -> Result<RouteTable> {
        let mut table = BTreeMap::new();
        for (path, route) in definitions {
            let mut headers = route
                .headers
                .iter()
                .map(|(name, value)| (name.clone(), location.substitute(value)))
                .collect::<Vec<_>>();
            if !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("Content-Type"))
            {
                headers.push((
                    "Content-Type".to_owned(),
                    "text/html; charset=utf-8".to_owned(),
                ));
            }
            let body = if let Some(file) = &route.body_file {
                fs::read(asset_path(file)?)?
            } else {
                location
                    .substitute(route.body.as_deref().unwrap_or_default())
                    .into_bytes()
            };
            table.insert(
                path.clone(),
                RouteResponse {
                    status: route.status.unwrap_or(200),
                    head_status: route.head_status,
                    headers,
                    body,
                    accept_markdown_body: route
                        .accept_markdown_body
                        .as_ref()
                        .map(|body| location.substitute(body).into_bytes()),
                    delay: Duration::from_millis(route.delay_ms),
                },
            );
        }
        Ok(table)
    };
    routes
        .set((
            load(&primary.input.routes)?,
            load(&primary.input.www_routes)?,
        ))
        .map_err(|_| anyhow::anyhow!("fixture routes initialized twice"))?;
    let origins = [
        Some(location.origin.clone()),
        location.alias.clone(),
        location.www_origin.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut config = configuration(group, &location, origins)?;
    if primary.input.tls.is_some() {
        config["_runtime"]["network"]["fixtureRootDer"] = json!(fs::read(asset_path(TLS_ROOT)?)?);
    }
    let options = options(group, mode, &location);
    let report = with_deadline(|cancel| {
        if let Some(browser) = browser {
            let mut collected =
                collect_pages_configured(&options, &config, cancel.clone(), |_| {})?;
            let browser_options = BrowserOptions {
                timeout_ms: options.timeout,
                mobile: options.mobile,
                simulate_interaction: options.simulate_interaction,
                user_agent: config["crawler"]["user_agent"]
                    .as_str()
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned),
                ..Default::default()
            };
            for page in &mut collected.pages {
                let rendered = browser
                    .render(
                        page.url.as_str(),
                        &page.fetcher,
                        &browser_options,
                        cancel.clone(),
                    )
                    .context("real Chromium collection failed")?;
                ensure!(
                    !rendered.html.trim().is_empty(),
                    "Chromium returned an empty DOM"
                );
                ensure!(
                    !options.mobile || rendered.mobile_html.is_some(),
                    "Chromium mobile collection failed: {}",
                    rendered.diagnostics
                );
                page.apply_browser_result(rendered);
            }
            analyze_contexts_configured(&options, &config, collected, cancel, |_| {})
        } else {
            audit_configured(&options, &config, cancel, |_| {})
        }
    })?;
    let target_url = match &primary.input.target_route {
        Some(path) => Url::parse(&format!("{}{path}", location.origin))?.to_string(),
        None => location.url.clone(),
    };
    Ok(Output {
        report,
        location,
        target_url,
        server: Some(server),
    })
}

fn with_deadline<T>(operation: impl FnOnce(Arc<AtomicBool>) -> Result<T>) -> Result<T> {
    std::thread::scope(|scope| {
        let finished = Arc::new((Mutex::new(false), Condvar::new()));
        struct WakeOnDrop(Arc<(Mutex<bool>, Condvar)>);
        impl Drop for WakeOnDrop {
            fn drop(&mut self) {
                *self.0 .0.lock().unwrap() = true;
                self.0 .1.notify_all();
            }
        }
        let _wake = WakeOnDrop(finished.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        let watcher = cancel.clone();
        scope.spawn(move || {
            let (lock, wake) = &*finished;
            let (_guard, time) = wake
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(20), |done| !*done)
                .unwrap();
            if time.timed_out() {
                watcher.store(true, Ordering::Relaxed);
            }
        });
        operation(cancel)
    })
}

fn path_matches(pattern: &str, actual: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        actual.starts_with(prefix)
    } else {
        pattern == actual
    }
}

fn compare_at(
    label: &str,
    data: &Value,
    pointer: &str,
    expected: Value,
    diagnostics: &mut Vec<String>,
) {
    let actual = data.pointer(pointer);
    if actual != Some(&expected) {
        diagnostics.push(format!(
            "{label} {pointer}: expected {expected}; observed {}",
            actual
                .map(Value::to_string)
                .unwrap_or_else(|| "<missing>".to_owned())
        ));
    }
}

fn expected_score(row: &Value) -> Option<f64> {
    let status = row["status"].as_str()?;
    let default = match status {
        "pass" => 100.,
        "warn" => 50.,
        "fail" => 0.,
        _ => return None,
    };
    static CONTRACT: OnceLock<Value> = OnceLock::new();
    let contract = CONTRACT.get_or_init(|| {
        serde_json::from_str(include_str!("../fixtures/scoring-outcome-policy.json"))
            .expect("independent scoring verdict contract")
    });
    let id = row["ruleId"].as_str()?;
    let evidence = &row["details"];
    if let Some([good, poor]) = contract["labBounds"][id].as_array().map(Vec::as_slice) {
        let value = evidence["value"].as_f64().filter(|x| *x >= 0.)?;
        if evidence["synthetic"] == true {
            return None;
        }
        let (good, poor) = (good.as_f64()?, poor.as_f64()?);
        let score = if value <= poor {
            100. - 50. * ((value - good) / (poor - good)).max(0.)
        } else {
            (100. - 50. * value / poor).max(0.)
        };
        return Some((score * 100.).round() / 100.);
    }
    let rendered = |name| match evidence[name].as_str() {
        Some("pass") => Some(100.),
        Some("fail") => Some(0.),
        _ => None,
    };
    match id {
        "a11y-color-contrast" | "a11y-touch-targets" | "a11y-link-text" => {
            return rendered("renderedEvidence")
        }
        id if id.starts_with("a11y-axe-") => return rendered("renderedEvidence"),
        "a11y-video-captions" => return rendered("observedCaptionAvailability"),
        "a11y-aria-labels" => {
            return evidence["unnamedAdditionalControls"].as_u64().map(|n| {
                if n == 0 {
                    100.
                } else {
                    0.
                }
            })
        }
        "a11y-landmark-regions" => {
            return evidence["landmarks"]["main"]["count"].as_u64().map(|n| {
                if n == 1 {
                    100.
                } else {
                    90.
                }
            })
        }
        "content-date-agreement" => {
            let sources = evidence["sources"].as_array()?;
            let published = sources
                .iter()
                .find(|source| source["name"] == "schema datePublished")?;
            let mut dates = sources
                .iter()
                .filter(|source| source["name"] == "time datetime")
                .peekable();
            dates.peek()?;
            return Some(if dates.any(|date| date["year"] == published["year"]) {
                100.
            } else {
                90.
            });
        }
        "content-mime-type" => {
            return if evidence.get("header").is_some_and(Value::is_null) {
                Some(50.)
            } else {
                evidence["mimeType"]
                    .as_str()
                    .map(|_| if status == "fail" { 0. } else { 100. })
            }
        }
        "crawl-sitemap-lastmod" => {
            let invalid = ["futureDates", "invalidDates"].iter().any(|key| {
                evidence[key]
                    .as_array()
                    .is_some_and(|dates| !dates.is_empty())
            });
            return Some(if invalid { 90. } else { 100. });
        }
        "security-csp-xss" => {
            return evidence["critical"]
                .as_array()
                .map(|items| if items.is_empty() { 100. } else { 0. })
                .or(Some(100.))
        }
        "mobile-horizontal-scroll" => {
            return evidence["renderedOverflow"]
                .as_bool()
                .map(|x| if x { 0. } else { 100. })
        }
        "legal-cookie-consent" => {
            return evidence["choiceControl"]
                .as_bool()
                .map(|x| if x { 100. } else { 0. })
        }
        "technical-404-page" => {
            return match evidence["statusCode"].as_u64() {
                Some(404 | 410) => Some(100.),
                Some(200) => Some(0.),
                Some(300..=399) => Some(90.),
                _ => None,
            }
        }
        "perf-render-blocking" => {
            return evidence["blockingScripts"].as_array().map(|scripts| {
                if scripts.is_empty() {
                    100.
                } else {
                    90.
                }
            })
        }
        "links-orphan-pages" if evidence["inboundLinkCount"] == 1 => return Some(100.),
        "links-whitespace-href" if status == "warn" => {
            return Some(
                if evidence["whitespaceOnlyCount"].as_u64().unwrap_or(0) > 0 {
                    0.
                } else {
                    90.
                },
            )
        }
        "images-picture-element" if status == "warn" => return Some(100.),
        "htmlval-missing-charset" if evidence["headerValue"].is_string() => return Some(100.),
        "redirect-http-refresh" | "redirect-meta-refresh" if evidence["delay"].is_number() => {
            return Some(90.)
        }
        _ => {}
    }
    if status == "warn" {
        let listed = |kind| {
            contract[kind]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|entry| entry == id))
        };
        if listed("binaryWarnings") {
            return Some(0.);
        }
        if listed("minorWarnings") {
            return Some(90.);
        }
    }
    Some(default)
}

fn assert_case(scenario: &Scenario<'_>, output: &Output) -> Value {
    let case = scenario.case;
    let expected = &case.expected;
    let mut diagnostics = Vec::new();
    let rows = output.report["categoryResults"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|category| category["results"].as_array().into_iter().flatten())
        .filter(|row| {
            row["ruleId"] == case.rule_id && row["details"]["pageUrl"] == output.target_url
        })
        .collect::<Vec<_>>();
    if rows.len() != 1 {
        diagnostics.push(format!(
            "expected exactly one {} result for {}; observed {}",
            case.rule_id,
            output.target_url,
            rows.len()
        ));
    }
    let actual = rows.first().copied().cloned().unwrap_or(Value::Null);
    compare_at(
        "report",
        &output.report,
        "/run/scoringVersion",
        json!(11),
        &mut diagnostics,
    );
    if rows.len() == 1 {
        if actual["reason"] == "unsupported" {
            diagnostics.push("production returned unsupported".to_owned());
        }
        compare_at(
            "result",
            &actual,
            "/status",
            json!(expected.status),
            &mut diagnostics,
        );
        if let Some(reason) = &expected.reason {
            compare_at(
                "result",
                &actual,
                "/reason",
                json!(reason),
                &mut diagnostics,
            );
        } else if !actual["reason"].is_null() {
            diagnostics.push(format!("unexpected reason {}", actual["reason"]));
        }
        let role = actual["scoringRole"].as_str().unwrap_or_default();
        let original_advisory = actual["advisory"] == true
            || (role == "measured" && actual["details"]["originalAdvisory"] == true);
        if original_advisory != expected.advisory {
            diagnostics.push(format!(
                "expected advisory={}; observed {}",
                expected.advisory, actual["advisory"]
            ));
        }
        if role == "measured" {
            if let Some(score) = expected_score(&actual) {
                let display = if score < 100. {
                    (score.round() as u64).min(99)
                } else {
                    100
                };
                compare_at(
                    "result",
                    &actual,
                    "/score",
                    json!(display),
                    &mut diagnostics,
                );
                if score.fract() != 0. {
                    compare_at(
                        "result",
                        &actual,
                        "/details/scoreExact",
                        json!(score),
                        &mut diagnostics,
                    );
                }
            } else {
                diagnostics.push("a measured scoring result must have a verified status".into());
            }
            if !actual["weight"].as_f64().is_some_and(|weight| weight > 0.) {
                diagnostics.push(format!(
                    "measured result has invalid weight {}",
                    actual["weight"]
                ));
            }
        } else if matches!(
            role,
            "diagnostic" | "advisory" | "not-applicable" | "unmeasured" | "unknown-applicability"
        ) {
            compare_at("result", &actual, "/weight", json!(0), &mut diagnostics);
            compare_at("result", &actual, "/score", Value::Null, &mut diagnostics);
        } else {
            diagnostics.push(format!("missing or invalid scoring role {role:?}"));
        }
        for (pointer, value) in &expected.evidence {
            compare_at(
                "evidence",
                &actual,
                pointer,
                output.location.json(value),
                &mut diagnostics,
            );
        }
        for (pointer, bounds) in &expected.numeric_evidence {
            let value = actual.pointer(pointer);
            if !value
                .and_then(Value::as_f64)
                .is_some_and(|value| bounds.includes(&value))
            {
                diagnostics.push(format!(
                    "numeric evidence {pointer}: expected {bounds:?}; observed {value:?}"
                ));
            }
        }
        if let Some(message) = &expected.message_contains {
            let fragment = output.location.substitute(message);
            if !actual["message"]
                .as_str()
                .is_some_and(|value| value.contains(&fragment))
            {
                diagnostics.push(format!(
                    "message should contain {fragment:?}; observed {}",
                    actual["message"]
                ));
            }
        }
    }
    for (pointer, value) in &expected.report {
        compare_at(
            "report",
            &output.report,
            pointer,
            output.location.json(value),
            &mut diagnostics,
        );
    }
    let mut requests = BTreeMap::new();
    if let Some(server) = &output.server {
        for (route, bounds) in &expected.requests {
            let count = if route.ends_with('*') {
                server
                    .requests
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(request, _)| path_matches(route, &request.path))
                    .count()
            } else {
                server.count(route)
            };
            requests.insert(route, count);
            if !bounds.includes(&count) {
                diagnostics.push(format!(
                    "requests for {route}: expected {bounds:?}; observed {count}"
                ));
            }
        }
    }
    let outcome = if diagnostics.is_empty() {
        "passed"
    } else {
        "failed"
    };
    record(
        scenario,
        outcome,
        actual,
        diagnostics,
        json!({
            "target_url":output.target_url,
            "entry_url":output.location.url,
            "origin":output.location.origin,
            "loopback_alias":output.location.alias,
            "www_origin":output.location.www_origin,
            "requests":requests,
            "report_evidence":expected.report.keys().map(|pointer| (pointer, output.report.pointer(pointer))).collect::<BTreeMap<_,_>>(),
        }),
    )
}

fn record(
    scenario: &Scenario<'_>,
    outcome: &str,
    actual: Value,
    diagnostics: Vec<String>,
    observation: Value,
) -> Value {
    json!({"case_id":scenario.case.case_id,"rule_id":scenario.case.rule_id,"outcome":outcome,"actual":actual,"diagnostics":diagnostics,"observation":observation})
}

#[cfg(test)]
mod assertion_tests {
    use super::*;

    #[test]
    fn resumed_http_entry_uses_the_effective_https_robots_policy_for_disclosure() {
        let server = Server::new_tls(
            fixture_tls(TlsFixture::Tls13Http1, None).unwrap(),
            |request| match request.path.as_str() {
                "/robots.txt" => Response::new(200, "User-agent: *\nDisallow: /restricted\n")
                    .header("Content-Type", "text/plain"),
                "/.well-known/security.txt" => Response::new(
                    200,
                    "Contact: mailto:team@example.test\nExpires: 2090-01-01T00:00:00Z\n",
                )
                .header("Content-Type", "text/plain; charset=utf-8"),
                _ => Response::html("<!doctype html><title>Local</title><main>Public page</main>"),
            },
        );
        let mut config = default_config();
        config["_runtime"]["network"]["fixtureRootDer"] =
            json!(fs::read(asset_path(TLS_ROOT).unwrap()).unwrap());
        config["_runtime"]["network"]["allowedOrigins"] = json!([server.base]);
        config["rules"]["enable"] = json!(["security-security-txt"]);
        let mut options = AuditOptions {
            url: server.url("/"),
            max_pages: 1,
            discover_sitemaps: Some(false),
            categories: vec!["security".into()],
            ..Default::default()
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let mut collected =
            collect_pages_configured(&options, &config, cancel.clone(), |_| {}).unwrap();
        let https = options.url.clone();
        let http = https.replacen("https://", "http://", 1);
        // Replay the entry chain so fixture CA trust remains scoped exclusively to HTTPS.
        let resumed = sonjoo::crawler::crawl(
            &http,
            &sonjoo::crawler::CrawlOptions {
                max_pages: 1,
                resume: Some(json!({"pages":[{
                    "url":http, "status":200, "html":"<main>Public page</main>",
                    "redirectChain":[{"url":http,"statusCode":301},{"url":https,"statusCode":200}]
                }]})),
                ..Default::default()
            },
            collected.pages[0].fetcher.clone(),
            cancel.clone(),
            |_| {},
        )
        .unwrap();
        assert_eq!(resumed.snapshot["pages"][0]["robotsTxtStatus"], 200);
        let [replayed] = resumed.pages.as_slice() else {
            panic!("expected the resumed entry page");
        };
        let page = &mut collected.pages[0];
        assert_eq!(replayed.robots_txt, page.robots_txt);
        // Keep the live HTTPS evidence while applying the replayed entry identity.
        page.url = replayed.url.clone();
        page.redirect_chain = replayed.redirect_chain.clone();
        options.url = http;
        options.crawl = true;
        let report =
            analyze_contexts_configured(&options, &config, collected, cancel, |_| {}).unwrap();
        let finding = &report["categoryResults"][0]["results"][0];
        assert_eq!(finding["ruleId"], "security-security-txt");
        assert_eq!(finding["details"]["state"], "valid");
        assert_eq!(finding["details"]["origin"], server.base);
        assert_eq!(finding["scoringRole"], "advisory");
        assert!(finding["score"].is_null());
        assert_eq!(server.count("/.well-known/security.txt"), 1);
    }

    #[test]
    fn tls_test_ca_requires_exact_origin_scope_and_still_verifies_the_leaf() {
        let normal = Server::new_tls(fixture_tls(TlsFixture::Tls13Http1, None).unwrap(), |_| {
            Response::html("<!doctype html><title>Local</title>")
        });
        let wrong_name = Server::new_tls(
            fixture_tls(TlsFixture::Tls13Http1, Some(TLS_OTHER_IP_LEAF)).unwrap(),
            |_| Response::html("<!doctype html><title>Wrong certificate</title>"),
        );
        let run = |server: &Server, config: &Value| {
            audit_configured(
                &AuditOptions {
                    url: server.url("/"),
                    timeout: 1_500,
                    save: false,
                    ..Default::default()
                },
                config,
                Arc::new(AtomicBool::new(false)),
                |_| {},
            )
        };
        let mut config = default_config();
        config["external_links"]["cache_ttl_days"] = json!(0);
        let failure = format!("{:#}", run(&normal, &config).unwrap_err());
        assert!(failure.to_lowercase().contains("certificate"), "{failure}");
        config["_runtime"]["network"]["fixtureRootDer"] =
            json!(fs::read(asset_path(TLS_ROOT).unwrap()).unwrap());
        config["_runtime"]["network"]["allowedOrigins"] =
            json!([normal.base, "https://example.test"]);
        let failure = run(&normal, &config).unwrap_err().to_string();
        assert!(failure.contains("exclusive HTTPS loopback"), "{failure}");
        config["_runtime"]["network"]["allowedOrigins"] = json!([wrong_name.base]);
        let failure = format!("{:#}", run(&wrong_name, &config).unwrap_err());
        assert!(
            failure.to_lowercase().contains("certificate")
                && failure.to_lowercase().contains("name"),
            "{failure}"
        );
        assert_eq!(normal.count("/"), 0);
        assert_eq!(wrong_name.count("/"), 0);
    }

    #[test]
    fn rejects_redirects_outside_the_fixture_origin() {
        let unrelated = Server::new(|_| Response::html("<title>Outside the fixture</title>"));
        let destination = unrelated.url("/outside");
        let entry = Server::new(move |_| Response::new(302, "").header("Location", &destination));
        let mut config = default_config();
        config["external_links"]["cache_ttl_days"] = json!(0);
        config["_runtime"]["network"]["allowedOrigins"] = json!([entry.base]);
        let error = audit_configured(
            &AuditOptions {
                url: entry.url("/"),
                timeout: 2_000,
                save: false,
                ..Default::default()
            },
            &config,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("outside the allowed origins"),
            "{error:#}"
        );
        assert_eq!(unrelated.count("/outside"), 0);
    }

    #[test]
    fn https_audit_uses_first_hsts_field_and_all_enforced_csp_policies() {
        const FIRST_HSTS: &str = "extension=\"a,b\"; includeSubDomains; max-age=31536000";
        let server = Server::new_tls(
            fixture_tls(TlsFixture::Tls13Http1, None).unwrap(),
            |request| {
                let (first, second) = if request.path == "/disabled" {
                    ("max-age=0", FIRST_HSTS)
                } else {
                    (FIRST_HSTS, "max-age=0")
                };
                Response::html("<!doctype html><title>Local</title>")
                    .header("Strict-Transport-Security", first)
                    .header("Strict-Transport-Security", second)
                    .header("Content-Security-Policy", "default-src 'self'")
                    .header("Content-Security-Policy", "frame-ancestors 'none'")
                    .header(
                        "Content-Security-Policy",
                        "require-trusted-types-for 'script'",
                    )
            },
        );
        let mut config = default_config();
        config["external_links"]["cache_ttl_days"] = json!(0);
        config["_runtime"]["network"]["fixtureRootDer"] =
            json!(fs::read(asset_path(TLS_ROOT).unwrap()).unwrap());
        config["_runtime"]["network"]["allowedOrigins"] = json!([server.base]);
        config["rules"]["enable"] = json!([
            "security-hsts",
            "security-csp",
            "security-x-frame-options",
            "security-trusted-types"
        ]);
        let report = |route| {
            audit_configured(
                &AuditOptions {
                    url: server.url(route),
                    timeout: 1_500,
                    save: false,
                    ..Default::default()
                },
                &config,
                Arc::new(AtomicBool::new(false)),
                |_| {},
            )
            .unwrap()
        };
        let finding = |report: &Value, id| {
            report["categoryResults"][0]["results"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["ruleId"] == id)
                .unwrap()
                .clone()
        };
        let protected = report("/protected");
        let hsts = finding(&protected, "security-hsts");
        let csp = finding(&protected, "security-csp");
        let framing = finding(&protected, "security-x-frame-options");
        let trusted_types = finding(&protected, "security-trusted-types");
        assert_eq!(
            [
                &hsts["status"],
                &csp["status"],
                &framing["status"],
                &trusted_types["status"]
            ],
            [
                &json!("pass"),
                &json!("pass"),
                &json!("pass"),
                &json!("pass")
            ],
            "Unexpected findings: {hsts}; {csp}; {framing}; {trusted_types}"
        );
        assert_eq!(hsts["details"]["maxAge"], 31536000);
        assert_eq!(hsts["details"]["headerValue"], FIRST_HSTS);
        assert_eq!(framing["details"]["hasFrameAncestors"], true);
        assert_eq!(trusted_types["details"]["requiresTrustedTypes"], true);
        let disabled = finding(&report("/disabled"), "security-hsts");
        assert_eq!(disabled["status"], "fail");
        assert_eq!(disabled["details"]["maxAge"], 0);
    }

    #[test]
    fn rejects_wrong_result_missing_duplicate_and_unsupported_rows() {
        let case: Case = serde_json::from_value(json!({
            "case_id":"core-title-present.missing-title",
            "rule_id":"core-title-present",
            "intent":"defect",
            "scenario":"A document without a title must fail.",
            "mode":"context",
            "prerequisites":"Complete HTML source.",
            "input":{"html":"<!doctype html><h1>Garden</h1>"},
            "expected":{"status":"fail","advisory":false,"evidence":{"/details/pageUrl":"{{url}}"}}
        }))
        .unwrap();
        let url = "https://example.test/".to_owned();
        let mut output = Output {
            report: Value::Null,
            location: Location {
                origin: "https://example.test".to_owned(),
                url: url.clone(),
                alias: None,
                www_origin: None,
                port: None,
            },
            target_url: url.clone(),
            server: None,
        };
        let scenario = Scenario {
            case: &case,
            input: case.input.as_ref().unwrap(),
            category: "core",
        };
        let healthy_report = json!({"ruleId":"core-title-present", "status":"fail", "score":0,
            "weight":7, "scoringRole":"measured", "details":{"pageUrl":url}});
        let mut incorrect = healthy_report.clone();
        incorrect["status"] = json!("pass");
        let mut incorrect_score = healthy_report.clone();
        incorrect_score["score"] = json!(100);
        let mut unscored_failure = healthy_report.clone();
        unscored_failure["weight"] = json!(0);
        let mut unsupported = healthy_report.clone();
        unsupported["status"] = json!("not-measured");
        unsupported["reason"] = json!("unsupported");
        let mut missing_evidence = healthy_report.clone();
        missing_evidence["details"]["pageUrl"] = json!("https://example.test/unrelated");
        for (rows, outcome, diagnostic) in [
            (vec![healthy_report.clone()], "passed", ""),
            (vec![incorrect], "failed", "expected \"fail\""),
            (vec![incorrect_score], "failed", "result /score"),
            (vec![unscored_failure], "failed", "invalid weight"),
            (
                vec![unsupported],
                "failed",
                "production returned unsupported",
            ),
            (vec![missing_evidence], "failed", "observed 0"),
            (vec![], "failed", "observed 0"),
            (
                vec![healthy_report.clone(), healthy_report],
                "failed",
                "observed 2",
            ),
        ] {
            output.report =
                json!({"run":{"scoringVersion":11},"categoryResults":[{"results":rows}]});
            let result = assert_case(&scenario, &output);
            assert_eq!(result["outcome"], outcome);
            assert!(
                result["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value.as_str().unwrap().contains(diagnostic))
                    || diagnostic.is_empty(),
                "{result}"
            );
        }
    }
}
