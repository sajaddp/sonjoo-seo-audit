use super::pipeline::{AnalysisPages, AuditInput, PageSpool, SpoolCollected};
use super::spooled::DiskRows;
use super::*;
use crate::crawl_inventory::Inventory;
use crate::crawl_store::{CrawlJournal, MobileSlots};
use crate::crawler::diagnostics;
use anyhow::Context as _;
#[path = "aeo.rs"]
mod aeo;
use crate::context::{ContextAccess, TransportOptions};
use crate::reports::summary::RuleCoverage;
use std::time::{Duration, Instant};

#[derive(Default)]
struct BrowserCoverage {
    attempted: usize,
    measured: usize,
    unavailable: bool,
    timed_out: bool,
    error_responses: usize,
    mobile_ineligible: usize,
    mobile_attempts: usize,
    mobile_usable: usize,
    mobile_budget_skips: usize,
    mobile_deadline_skips: usize,
}

impl BrowserCoverage {
    fn record(&mut self, page: &Context, trusted_render: bool) {
        let diagnostics = page.render_diagnostics.as_ref().unwrap_or(&Value::Null);
        if page.rendered_html.is_none() && diagnostics.is_null() {
            return;
        }
        self.attempted += 1;
        if trusted_render && !diagnostics["renderError"].is_string() {
            self.measured += 1;
            match diagnostics["mobileCaptureState"].as_str() {
                Some("ineligible") => self.mobile_ineligible += 1,
                Some("budget") => self.mobile_budget_skips += 1,
                Some("deadline") => self.mobile_deadline_skips += 1,
                _ if page.mobile_html.is_some() => {
                    self.mobile_attempts += 1;
                    self.mobile_usable += 1;
                }
                _ if diagnostics["mobileRenderError"].is_string() => self.mobile_attempts += 1,
                _ => {}
            }
        } else if page.rendered_html.is_some()
            && !diagnostics["renderError"].is_string()
            && !(200..300).contains(
                &diagnostics["documentStatus"]
                    .as_u64()
                    .unwrap_or(u64::from(page.status)),
            )
        {
            self.error_responses += 1;
        }
        self.unavailable |= diagnostics["browserUnavailable"] == true;
        self.timed_out |= diagnostics["captureState"] == "timeout";
    }

    fn mobile_report(&self, enabled: bool, crawl_report: &Value) -> Value {
        // An interrupted capture consumes its reservation even if the page was retried.
        let attempted = crawl_report["mobileAttempts"]
            .as_u64()
            .unwrap_or_default()
            .max(self.mobile_attempts as u64);
        let eligible = self.measured - self.mobile_ineligible;
        let skipped = eligible - self.mobile_attempts;
        let unavailable = skipped - self.mobile_budget_skips - self.mobile_deadline_skips;
        json!({
            "enabled": enabled, "eligible": eligible, "attempted": attempted,
            "usable": self.mobile_usable, "failed": attempted - self.mobile_usable as u64,
            "skipped": skipped, "skippedByReason": {
                "budget": self.mobile_budget_skips, "deadline": self.mobile_deadline_skips,
                "disabled": if enabled {0} else {unavailable},
                "unavailable": if enabled {unavailable} else {0},
            }
        })
    }

    fn report(&self, requested: bool, pages: usize) -> Value {
        let only_http_errors =
            self.error_responses > 0 && self.error_responses + self.measured == pages;
        let (state, reason) = if !requested && self.attempted == 0 {
            ("disabled", "")
        } else if self.measured == pages && pages > 0 {
            ("complete", "")
        } else if only_http_errors {
            (
                if self.measured > 0 {
                    "partial"
                } else {
                    "failed"
                },
                "The browser captured HTML, but non-2xx responses cannot verify page content.",
            )
        } else if self.measured > 0 {
            (
                "partial",
                if self.timed_out {
                    "Browser rendering timed out on some pages."
                } else if self.unavailable {
                    "Chromium was unavailable for some pages."
                } else {
                    "Some pages lack usable rendered evidence."
                },
            )
        } else if self.unavailable {
            ("unavailable", "Chromium could not start.")
        } else if self.timed_out {
            ("failed", "Browser rendering timed out.")
        } else {
            ("failed", "No usable rendered pages were recorded.")
        };
        let mut coverage =
            json!({"state":state,"attempted":self.attempted,"measured":self.measured});
        if !reason.is_empty() {
            let action = if only_http_errors {
                "Check whether the HTTP responses were expected."
            } else if self.unavailable {
                "Run sonjoo self doctor to check Chromium, then rerun the audit."
            } else {
                "Review the missing measurements before rerunning the audit."
            };
            coverage["notice"] = json!(format!(
                "{reason} Usable browser evidence for {} of {} pages. JavaScript and page speed checks may be incomplete. {action}",
                self.measured, pages
            ));
        }
        coverage
    }
}

#[derive(Default)]
pub struct Collected {
    pub pages: Vec<Context>,
    pub attempted: usize,
    pub failures: usize,
    pub crawl_report: Value,
    pub page_records: Vec<Value>,
    pub crawl_snapshot: Option<Value>,
}

pub struct JournalCollection {
    pub(crate) inventory: Inventory,
    pub collected: Collected,
    pub(crate) robots_txt: Option<String>,
    pub(crate) pages: crate::crawler::JournalPages,
    pub(crate) sitemap_urls: Option<Arc<crate::sitemap::Rows>>,
}

impl JournalCollection {
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}
fn sitemap_coverage(page: &Context) -> Option<(bool, Option<Vec<Value>>)> {
    let inventory = page.sitemap_inventory.as_deref()?;
    let complete = inventory["complete"].as_bool()?;
    let gaps = inventory["gaps"].as_array().filter(|gaps| {
        !gaps.is_empty()
            && !(gaps.len() == 1
                && crate::sitemap::sitemap_absent(&gaps[0])
                && page
                    .robots_txt
                    .as_deref()
                    .is_none_or(|body| crate::sitemap::sitemap_declarations(body).next().is_none()))
    });
    Some((complete, gaps.cloned()))
}

fn number(config: &Value, section: &str, key: &str, fallback: f64) -> f64 {
    config[section][key].as_f64().unwrap_or(fallback)
}
fn configure_fetcher(
    base: Fetcher,
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    scoped_replay: bool,
) -> Result<Fetcher> {
    let options = TransportOptions {
        concurrency: number(config, "external_links", "concurrency", 5.).ceil() as usize,
        per_host_concurrency: number(config, "crawler", "per_host_concurrency", 2.).ceil() as usize,
        timeout_ms: number(config, "external_links", "timeout_ms", 10000.) as u64,
        max_retry_after_ms: number(config, "crawler", "max_retry_after_ms", 120000.) as u64,
        backoff_base_ms: 5000,
        refresh: opts.refresh,
        user_agent: config["crawler"]["user_agent"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(crate::AUDIT_USER_AGENT)
            .into(),
    };
    let network = &config["_runtime"]["network"];
    let mode = network["mode"].as_str().unwrap_or("auto");
    if !["auto", "strict", "open"].contains(&mode) {
        bail!("Invalid network policy mode");
    }
    let allow_hosts: Vec<String> =
        serde_json::from_value(network["allowHosts"].clone()).unwrap_or_default();
    let mut fetcher = base
        .with_cancel(cancel)
        .with_options(options)
        .with_network_mode(mode, allow_hosts);
    fetcher.respect_robots = !opts.landing_pages.is_empty()
        || !opts.staging
            && config["crawler"]["respect_robots"]
                .as_bool()
                .unwrap_or(true);
    if let Some(origins) = network.get("allowedOrigins") {
        let origins: Vec<String> = serde_json::from_value(origins.clone())?;
        let origins = origins
            .iter()
            .map(|value| {
                let url = validate_url(value)?;
                let origin = url.origin();
                if origin.ascii_serialization() != *value {
                    bail!("Network origin must be an HTTP origin without a path");
                }
                Ok(origin)
            })
            .collect::<Result<Vec<_>>>()?;
        fetcher = fetcher.restrict_origins(origins);
    }
    if let Some(root) = network.get("fixtureRootDer") {
        fetcher = fetcher.with_fixture_root(serde_json::from_value(root.clone())?)?;
    }
    if scoped_replay {
        fetcher = fetcher.restrict_origins(vec![]);
    } else if let Some(cache) = open_link_cache(config) {
        fetcher = fetcher.with_status_cache(cache);
    }
    if opts.crawl {
        fetcher.configure_cache(crate::config::crawl_memory_budget(config)?)?;
    }
    Ok(fetcher)
}
fn open_link_cache(config: &Value) -> Option<Arc<crate::external::LinkCache>> {
    if config["crawler"].get("network_profile").is_some()
        || config["_runtime"]["signIn"].is_string()
    {
        return None;
    }
    let ttl = number(config, "external_links", "cache_ttl_days", 7.);
    if config["external_links"]["enabled"] == false || ttl <= 0. {
        return None;
    }
    crate::external::LinkCache::open(crate::storage::home().join("link-cache.db"), ttl)
        .ok()
        .map(Arc::new)
}
fn browser_options(opts: &AuditOptions, config: &Value) -> crate::browser::BrowserOptions {
    crate::browser::BrowserOptions {
        timeout_ms: opts.timeout,
        mobile: opts.mobile,
        simulate_interaction: opts.simulate_interaction && !opts.crawl,
        executable: None,
        user_agent: config["crawler"]["user_agent"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned),
    }
}
pub fn collect_pages(
    opts: &AuditOptions,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<Collected> {
    collect_pages_configured(opts, &crate::config::default_config(), cancel, progress)
}
pub fn collect_pages_configured(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<Collected> {
    collect_pages_with_journal(opts, config, cancel, None, progress)
}

pub fn collect_pages_with_journal(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    journal: Option<&crate::crawl_store::CrawlJournal>,
    progress: impl FnMut(Value),
) -> Result<Collected> {
    collect_pages_impl(
        opts,
        config,
        cancel,
        CollectionMode::Owned(journal),
        progress,
    )
    .map(|(collected, _, _)| collected)
}

pub fn collect_journal_snapshot(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    journal: &crate::crawl_store::CrawlJournal,
    progress: impl FnMut(Value),
) -> Result<JournalCollection> {
    let (collected, details, index) = collect_pages_impl(
        opts,
        config,
        cancel,
        CollectionMode::Journal(journal),
        progress,
    )?;
    let (pages, robots_txt, sitemap_urls) =
        details.context("Journal crawl did not return page metadata")?;
    Ok(JournalCollection {
        inventory: index.context("Missing journal inventory")?,
        collected,
        pages,
        robots_txt,
        sitemap_urls,
    })
}

type JournalDetails = (
    crate::crawler::JournalPages,
    Option<String>,
    Option<Arc<crate::sitemap::Rows>>,
);

enum CollectionMode<'a> {
    Owned(Option<&'a crate::crawl_store::CrawlJournal>),
    Journal(&'a crate::crawl_store::CrawlJournal),
    Spool(
        &'a mut PageSpool,
        Option<&'a CrawlJournal>,
        Option<Arc<crate::captures::Capture>>,
    ),
    Single,
}

fn collect_pages_impl(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    mode: CollectionMode<'_>,
    mut progress: impl FnMut(Value),
) -> Result<(Collected, Option<JournalDetails>, Option<Inventory>)> {
    opts.validate()?;
    crate::config::assert_runnable_config(config, None, &opts.categories)?;
    aborted(&cancel)?;
    let started_at = jiff::Timestamp::now().as_millisecond();
    let url = validate_url(&opts.url)?;
    let mut fetcher = configure_fetcher(
        Fetcher::new(&url, opts.timeout).with_network_profile(
            config["crawler"]["network_profile"].as_str(),
            config["_runtime"]["network"]["mcp"] == true,
        )?,
        opts,
        config,
        cancel.clone(),
        false,
    )?;
    if let Some(simulation) =
        crate::crawler::robots_store::Simulation::configured(&config["crawler"])?
    {
        if !opts.crawl
            || opts.staging
            || opts.sitemap_only
            || !opts.seed_urls.is_empty()
            || simulation.origin != url.origin().ascii_serialization()
        {
            bail!(
                "Robots simulation requires a linked crawl on the explicitly authorized origin without staging mode"
            );
        }
        fetcher.simulated_robots = Some(simulation.text.into());
    }
    if let Some(marker) = config["_runtime"]["signIn"].as_str() {
        progress(json!({"activity":"Opening a private sign-in window…"}));
        fetcher = fetcher.signed_in(marker)?;
    }
    let network_evidence = fetcher.network_evidence();
    if let Some(route) = &network_evidence {
        progress(json!({"activity":"Using a scoped local network profile","networkProfile":route}));
    }
    if fetcher.login.is_none()
        && !opts.sitemap_only
        && opts.seed_urls.is_empty()
        && !matches!(
            mode,
            CollectionMode::Journal(_)
                | CollectionMode::Owned(Some(_))
                | CollectionMode::Spool(_, Some(_), _)
        )
    {
        fetcher.pin_entry_redirects(url.as_str())?;
    }
    if opts.crawl {
        progress(
            json!({"phase":"crawling","activity":null,"pages":{"completed":0,"total":opts.max_pages,"currentUrl":opts.url}}),
        );
        let filter = crate::url_filter::UrlFilterOptions::from_crawler_config(&config["crawler"]);
        let options = crate::crawler::CrawlOptions {
            resume: None,
            max_pages: opts.max_pages,
            memory_budget_bytes: crate::config::crawl_memory_budget(config)?,
            concurrency: opts.concurrency,
            timeout_ms: opts.timeout,
            filter,
            landing_pages: opts.landing_pages.clone(),
            respect_robots: fetcher.respect_robots,
            delay_ms: number(config, "crawler", "delay_ms", 100.) as u64,
            per_host_delay_ms: number(config, "crawler", "per_host_delay_ms", 200.) as u64,
            per_host_concurrency: config["crawler"]["per_host_concurrency"]
                .as_f64()
                .map(|n| n.ceil() as usize),
            respect_crawl_delay: !opts.staging
                && !opts.ignore_crawl_delay
                && config["crawler"]["respect_crawl_delay"]
                    .as_bool()
                    .unwrap_or(true),
            max_retry_after_ms: number(config, "crawler", "max_retry_after_ms", 120000.) as u64,
            backoff_base_ms: 5000,
            deadline: opts
                .max_duration
                .map(|s| s as f64)
                .or_else(|| {
                    config["crawler"]["max_duration_s"]
                        .as_f64()
                        .filter(|s| *s > 0.)
                })
                .map(|s| Instant::now() + Duration::from_secs_f64(s)),
            user_agent: config["crawler"]["user_agent"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(crate::AUDIT_USER_AGENT)
                .into(),
            collect_sitemap: fetcher.login.is_none(),
            discover_sitemaps: opts.sitemap_discovery_enabled(config),
            seed_urls: opts.seed_urls.clone(),
            sitemap_only: opts.sitemap_only,
        };
        fetcher.crawl_deadline = options.deadline;
        let transport = fetcher.clone();
        let browser_options = browser_options(opts, config);
        let profile = crate::browser::RenderingProfile::from_config(config)?;
        let deadline = options.deadline;
        let browser = opts.measure_cwv.then(|| {
            crate::browser::BrowserSession::new_until(&browser_options, cancel.clone(), deadline)
        });
        let mobile_slots = if opts.mobile && opts.measure_cwv {
            let journal = match &mode {
                CollectionMode::Owned(job) | CollectionMode::Spool(_, job, _) => *job,
                CollectionMode::Journal(job) => Some(*job),
                CollectionMode::Single => None,
            };
            Some(MobileSlots::new(journal, opts.mobile_budget)?)
        } else {
            None
        };
        let render = |url: &str,
                      fetcher: &Fetcher,
                      memory: &mut crate::browser::CaptureMemory,
                      on_settle: &dyn Fn()|
         -> Result<crate::browser::BrowserResult> {
            match browser
                .as_ref()
                .expect("renderer only installed for rendered crawls")
            {
                Ok(browser) => browser.render_with_profile(
                    url,
                    fetcher,
                    &browser_options,
                    cancel.clone(),
                    crate::browser::RenderContext {
                        profile: &profile,
                        crawl_deadline: deadline,
                        memory,
                        activity: &mut |_| {},
                        on_settle,
                        mobile_slots: mobile_slots.as_ref(),
                    },
                ),
                Err(error) => Err(anyhow!("Chromium unavailable: {error:#}")),
            }
        };
        let renderer = opts
            .measure_cwv
            .then_some(&render as &crate::crawler::AuditRenderer);
        let update_progress = |mut update: Value| {
            if update.get("event").is_some() {
                progress(json!({"crawlEvent":update}));
            } else {
                update["crawlEvent"] = Value::Null;
                progress(update);
            }
        };
        let scope = (&options, opts.crawl_depth_limit(config));
        let (mut outcome, streamed) = match mode {
            CollectionMode::Journal(journal) => {
                let (outcome, pages) = crate::crawler::crawl_journal_only(
                    &opts.url,
                    scope,
                    fetcher,
                    cancel.clone(),
                    renderer,
                    journal,
                    update_progress,
                )?;
                (outcome, Some(pages))
            }
            CollectionMode::Spool(spool, journal, captures) => {
                fetcher.capture = captures;
                if let Some(job) = journal {
                    let (file, started) = job.capture_file()?;
                    spool.attach_capture(file, started);
                } else {
                    spool.started_at = Some(started_at);
                }
                (
                    crate::crawler::crawl_with_page_spool(
                        &opts.url,
                        scope,
                        fetcher,
                        cancel.clone(),
                        renderer,
                        (spool, journal),
                        update_progress,
                    )?,
                    None,
                )
            }
            CollectionMode::Owned(journal) => (
                crate::crawler::crawl_with_journal(
                    &opts.url,
                    scope,
                    fetcher,
                    cancel.clone(),
                    renderer,
                    journal,
                    update_progress,
                )?,
                None,
            ),
            CollectionMode::Single => bail!("Single-page collection cannot crawl"),
        };
        if transport
            .login
            .as_ref()
            .is_some_and(|login| login.stopped.load(std::sync::atomic::Ordering::Acquire))
        {
            bail!(
                "Private session closed or the signed-in page check failed. No login page was scored."
            );
        }
        transport.check_body_staging()?;
        for page in &mut outcome.pages {
            page.now = Some(started_at);
            page.collect_tls = true;
        }
        let mut records = outcome.records;
        for record in &mut records {
            if let Some(sources) = record["url"]
                .as_str()
                .and_then(|url| outcome.discovery_sources.get(url))
            {
                record["discoverySources"] = json!(sources);
            }
        }
        if opts.measure_cwv
            && let Some(evidence) = profile.evidence(opts.timeout)
        {
            outcome.snapshot["renderingProfile"] = evidence;
        }
        if let Some(evidence) = network_evidence {
            outcome.snapshot["networkProfile"] = evidence;
        }
        let not_fetched = outcome.index.not_fetched;
        let blocked = outcome.index.blocked;
        let mut report = json!({"rateLimitedPages":outcome.index.rate_limited,"rateLimitedHosts":outcome.report["rateLimitedHosts"],"notFetched":not_fetched+blocked,"abandonedHosts":outcome.report["abandonedHosts"],"stoppedByDeadline":outcome.report["stoppedByDeadline"],"crawlDelayApplied":outcome.report["crawlDelay"]});
        report["diagnostics"] = outcome.diagnostics;
        if let Some(slots) = mobile_slots {
            report["mobileAttempts"] = json!(slots.attempts());
        }
        if let Some(simulation) = outcome.report.get_mut("robotsSimulation") {
            report["robotsSimulation"] = simulation.take();
        }
        if let Some(discovery) = outcome.report.get("discovery") {
            report["discovery"] = discovery.clone();
        }
        let collected = Collected {
            pages: outcome.pages,
            attempted: outcome.index.len() + not_fetched,
            failures: outcome.index.errors + not_fetched + blocked,
            crawl_report: report,
            page_records: records,
            crawl_snapshot: Some(outcome.snapshot),
        };
        let details = streamed.map(|pages| (pages, outcome.robots_txt, outcome.sitemap.rows));
        return Ok((collected, details, Some(outcome.index)));
    }
    progress(
        json!({"phase":"auditing","activity":"Fetching the entry page…","pages":{"completed":0,"total":1,"currentUrl":opts.url}}),
    );
    let budget = crate::resource::MemoryBudget::new(
        opts.measure_cwv,
        crate::config::crawl_memory_budget(config)?,
    )?;
    crate::resource::telemetry::bind(&budget);
    budget.refresh();
    let mut lease = budget.reserve().ok_or_else(|| budget.exhausted())?;
    let mut page = fetcher.fetch(url.as_str())?;
    let mut diagnostics = json!({"maxPages":1,"renderRequested":opts.measure_cwv,"stopReason":"single-page","httpStatus":page.status,"redirects":page.redirect_chain.len().saturating_sub(1)});
    if page.status >= 400 {
        diagnostics["nextAction"] = json!(crate::run_diagnostics::action("http"));
    }
    progress(json!({"diagnostics":diagnostics}));
    if matches!(page.status, 429 | 503) {
        let requested = crate::context::parse_retry_after(
            page.header("retry-after"),
            jiff::Timestamp::now().as_millisecond().max(0) as u64,
        );
        let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
        bail!(
            "rate-limited: {}",
            crate::crawler::rate_limited_message(
                host,
                page.status,
                requested.map(|ms| (ms as f64 / 1000.).round() as u64)
            )
        );
    }
    page.url = url;
    lease.grow("entry HTML", page.parser_cost()?)?;
    let mut context = Context::from_page(page, fetcher);
    context.capture_lease = Some(lease);
    validate_entry(&context)?;
    context.now = Some(started_at);
    context.collect_tls = true;
    progress(json!({"activity":"Checking robots.txt…"}));
    let effective = context.document_url().into_owned();
    let robots = context
        .fetch_url(effective.join("/robots.txt")?.as_str())
        .ok();
    context.robots_response_status = robots.as_ref().map(|page| page.status);
    context.robots_txt = robots.filter(|p| p.status == 200).map(|p| p.html);
    if let Some(body) = &context.robots_txt {
        context
            .capture_lease
            .as_mut()
            .context("Missing capture reservation")?
            .grow(
                "robots.txt evidence",
                crate::crawler::robots_store::evidence_cost(body)?,
            )?;
    }
    aborted(&cancel)?;
    progress(json!({"activity":"Checking sitemap…"}));
    let mut inventory_lease = crate::resource::OwnedDocument::new(budget);
    let mut sitemap = crate::sitemap::fetch_indexed(
        &context.fetcher,
        effective.as_str(),
        context.robots_txt.as_deref(),
        &mut inventory_lease,
    )?;
    crate::sitemap::note_robots_status(&mut sitemap, context.robots_response_status);
    inventory_lease.remeasure(&sitemap)?;
    if matches!(mode, CollectionMode::Owned(_)) {
        sitemap.materialize(&mut inventory_lease)?;
    } else if let Some(rows) = &sitemap.rows {
        rows.index_urls(&context.url_filter_options)?;
    }
    context.inventory_lease = Some(Arc::new(inventory_lease));
    let sitemap = crate::sitemap::share_inventory(sitemap);
    crate::sitemap::apply_inventory(&mut context, &sitemap);
    Ok((
        Collected {
            pages: vec![context],
            attempted: 1,
            ..Default::default()
        },
        None,
        None,
    ))
}
fn validate_entry(page: &Context) -> Result<()> {
    if let Some(reason) =
        unauditable_reason(page.url.as_str(), page.header("content-type"), &page.html)
    {
        bail!("non-html: {reason}");
    }
    if page.status >= 400 {
        let final_url = page.document_url();
        let via = if final_url.as_ref() != &page.url {
            format!(" (redirected to {final_url})")
        } else {
            String::new()
        };
        bail!("http-error: The page returned HTTP {}{via}.", page.status);
    }
    Ok(())
}

/// Match the reference's refusal order before any rule can score an error document.
fn unauditable_reason(url: &str, content_type: Option<&str>, html: &str) -> Option<String> {
    use crate::rules::group2::jsonld::is_js_whitespace;
    if html.chars().all(is_js_whitespace) {
        return Some(format!(
            "{url} returned an empty response body, so there is nothing to audit"
        ));
    }
    let media_type = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim_matches(is_js_whitespace)
        .to_ascii_lowercase();
    if !media_type.is_empty()
        && !["text/html", "application/xhtml+xml"].contains(&media_type.as_str())
    {
        return Some(format!(
            "{url} returned {media_type}, which is not an HTML page"
        ));
    }
    if media_type.is_empty() && !has_html_markup(html) {
        return Some(format!("{url} returned no Content-Type and no HTML markup"));
    }
    None
}
fn render_single(
    opts: &AuditOptions,
    config: &Value,
    collected: &mut Collected,
    cancel: Arc<AtomicBool>,
    progress: &mut impl FnMut(Value),
) -> Result<()> {
    if !opts.measure_cwv || opts.crawl {
        return Ok(());
    }
    let options = browser_options(opts, config);
    let profile = crate::browser::RenderingProfile::from_config(config)?;
    progress(json!({"phase":"auditing","activity":"Starting Chromium…"}));
    let browser = match crate::browser::BrowserSession::new(&options, cancel.clone()) {
        Ok(browser) => browser,
        Err(e) => {
            aborted(&cancel)?;
            progress(json!({"activity":format!("Browser measurements unavailable: {e}")}));
            let mut diagnostics = crate::browser::failure_diagnostics(e);
            diagnostics["browserUnavailable"] = json!(true);
            for page in &mut collected.pages {
                page.render_diagnostics = Some(diagnostics.clone());
            }
            return Ok(());
        }
    };
    for page in &mut collected.pages {
        aborted(&cancel)?;
        let budget = &page
            .capture_lease
            .as_ref()
            .context("missing page reservation")?
            .budget;
        let mut memory = crate::browser::CaptureMemory::new(budget.clone());
        let result = browser.render_with_profile(
            page.url.as_str(),
            &page.fetcher,
            &options,
            cancel.clone(),
            crate::browser::RenderContext {
                profile: &profile,
                crawl_deadline: None,
                memory: &mut memory,
                activity: &mut |activity| progress(json!({"activity":activity})),
                on_settle: &|| {},
                mobile_slots: None,
            },
        );
        memory.check()?;
        page.browser_memory = Some(memory);
        match result {
            Ok(result) => {
                page.admit_rendered_document(&result.html)?;
                page.apply_browser_result(result);
            }
            Err(error) => {
                aborted(&cancel)?;
                page.render_diagnostics = Some(crate::browser::failure_diagnostics(error));
            }
        }
    }
    progress(json!({"activity":null}));
    Ok(())
}
pub fn audit(
    opts: &AuditOptions,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<Value> {
    audit_configured(opts, &crate::config::default_config(), cancel, progress)
}

/// Audit as a complete report value. Use [`audit_spooled`] to consume findings incrementally.
pub fn audit_configured(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<Value> {
    audit_spooled(opts, config, cancel, progress)?.into_value()
}

/// Audit using a bounded per-category staging area for report rows.
pub fn audit_spooled(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<SpooledAudit> {
    audit_for_store(opts, config, cancel, progress, None)
}

/// Bind a saved audit to its store until the report transaction commits.
/// Unsaved callers use the same spool with anonymous temporary storage.
pub fn audit_for_store(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
    destination: Option<(&std::path::Path, &str)>,
) -> Result<SpooledAudit> {
    audit_observed(opts, config, cancel, progress, destination, None)
}

pub(crate) fn audit_observed(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(Value),
    destination: Option<(&std::path::Path, &str)>,
    observer: Option<pipeline::PageObserver>,
) -> Result<SpooledAudit> {
    let mut journal = if let Some((database, scope)) =
        destination.filter(|_| opts.crawl && config["_runtime"]["signIn"].is_null())
    {
        opts.validate()?;
        crate::config::assert_runnable_config(config, None, &opts.categories)?;
        aborted(&cancel)?;
        let (job, resumed) = CrawlJournal::audit_work(database, scope, opts, config)?;
        progress(json!({"checkpointId":job.id(),"resumed":resumed}));
        Some(job)
    } else {
        None
    };
    let captures = config["_runtime"]["captureMiB"]
        .as_u64()
        .map(|n| crate::captures::Capture::new(n, config["_runtime"]["warc"] == true))
        .transpose()?
        .map(Arc::new);
    let collected = collect_audit(
        opts,
        config,
        cancel.clone(),
        &mut progress,
        &mut journal,
        captures.clone(),
        observer,
    )?;
    let mut report = analyze_contexts_with_rows(opts, config, collected, cancel, progress, true)?;
    report.captures = captures;
    report.checkpoint = journal.map(|j| std::sync::Mutex::new(Some(j)));
    Ok(report)
}

/// Collect a crawl for indexed reads or subsequent analysis without retaining page bodies.
pub fn collect_spooled_audit(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<SpoolCollected> {
    collect_spooled(opts, config, cancel, progress, &mut None, None, None)
}

fn collect_spooled(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
    journal: &mut Option<CrawlJournal>,
    captures: Option<Arc<crate::captures::Capture>>,
    observer: Option<pipeline::PageObserver>,
) -> Result<SpoolCollected> {
    anyhow::ensure!(opts.crawl, "A spooled collection requires crawl mode");
    let mut pages = PageSpool::new()?;
    pages.observer = observer;
    let (collected, _, index) = collect_pages_impl(
        opts,
        config,
        cancel,
        CollectionMode::Spool(&mut pages, journal.as_ref(), captures),
        progress,
    )?;
    pages.observer = None;
    if !opts.sitemap_only && opts.seed_urls.is_empty() {
        let target =
            crate::url_filter::UrlFilter::normalize_with_options(&opts.url, &pages.filters);
        for index in 0..pages.len() {
            if pages.url(index)? == target {
                let entry = pages.read(index)?;
                if let Err(error) = validate_entry(&entry) {
                    // A completed, invalid entry can never pass on replay. Keep
                    // checkpoints for interrupted collection and read failures.
                    if let Some(job) = journal.take() {
                        drop(pages);
                        job.discard_work()?;
                    }
                    return Err(error);
                }
                break;
            }
        }
    }
    Ok(SpoolCollected {
        pages,
        attempted: collected.attempted,
        failures: collected.failures,
        crawl_report: collected.crawl_report,
        page_records: index.context("Missing audit inventory")?,
        crawl_snapshot: collected.crawl_snapshot,
    })
}

fn collect_audit(
    opts: &AuditOptions,
    config: &Value,
    cancel: Arc<AtomicBool>,
    progress: &mut impl FnMut(Value),
    journal: &mut Option<CrawlJournal>,
    captures: Option<Arc<crate::captures::Capture>>,
    observer: Option<pipeline::PageObserver>,
) -> Result<AuditInput> {
    if opts.crawl {
        return collect_spooled(opts, config, cancel, progress, journal, captures, observer)
            .map(AuditInput::from);
    }
    let (mut collected, _, _) = collect_pages_impl(
        opts,
        config,
        cancel.clone(),
        CollectionMode::Single,
        &mut *progress,
    )?;
    render_single(opts, config, &mut collected, cancel, progress)?;
    if let Some(page) = collected.pages.first()
        && let Some(render) = &page.render_diagnostics
        && render["renderError"].is_string()
    {
        let mut observed = json!({"maxPages":1,"renderRequested":opts.measure_cwv,"stopReason":"single-page","httpStatus":page.status,"redirects":page.redirect_chain.len().saturating_sub(1)});
        crate::run_diagnostics::observe(
            &mut observed,
            "browser",
            page.url.as_str(),
            match render["timeoutPhase"].as_str() {
                Some(phase) => json!({"timeoutPhase":phase}),
                None => json!("incomplete"),
            },
            progress,
        );
    }
    collected.try_into()
}
pub fn analyze_contexts(
    opts: &AuditOptions,
    collected: Collected,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<Value> {
    analyze_contexts_configured(
        opts,
        &crate::config::default_config(),
        collected,
        cancel,
        progress,
    )
}
pub fn analyze_contexts_configured(
    opts: &AuditOptions,
    config: &Value,
    collected: Collected,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<Value> {
    analyze_contexts_with_rows(opts, config, collected.try_into()?, cancel, progress, false)?
        .into_value()
}

/// Analyze captured pages and write their findings to the existing report spool.
pub fn analyze_spooled_contexts(
    opts: &AuditOptions,
    config: &Value,
    collected: SpoolCollected,
    cancel: Arc<AtomicBool>,
    progress: impl FnMut(Value),
) -> Result<SpooledAudit> {
    analyze_contexts_with_rows(opts, config, collected.into(), cancel, progress, false)
}

// Count the serialized inventory and field records, including repeated URLs
// and empty outcomes. The value quota alone cannot bound these two spools.
const EXTRACTION_SPOOL_BYTES: usize = 256 * 1024 * 1024;
fn extraction_record(value: &Value, remaining: &mut usize) -> Result<String> {
    let data = serde_json::to_string(value)?;
    *remaining = remaining.checked_sub(data.len()).context(
        "Extraction records exceed the 256 MiB temporary data limit. Reduce the number of rules or URLs.",
    )?;
    Ok(data)
}

fn analyze_contexts_with_rows(
    opts: &AuditOptions,
    config: &Value,
    collected: AuditInput,
    cancel: Arc<AtomicBool>,
    mut progress: impl FnMut(Value),
    owns_fetcher: bool,
) -> Result<SpooledAudit> {
    let mut budget =
        crate::resource::MemoryBudget::new(false, crate::config::crawl_memory_budget(config)?)?;
    let warnings = crate::config::assert_runnable_config(config, None, &opts.categories)?;
    let AuditInput {
        mut pages,
        attempted,
        mut failures,
        crawl_report,
        page_records,
        crawl_snapshot,
    } = collected;
    pages.bind_budget(&mut budget)?;
    crate::resource::telemetry::bind(&budget);
    let mut disk = DiskRows::with_budget(config, budget.clone())?;
    let list_mode = opts.sitemap_only || !opts.seed_urls.is_empty();
    let mut excluded_pages = AnalysisPages::Memory(Vec::new());
    if list_mode {
        excluded_pages = pages.extract_if(|page| {
            let reason = if (200..300).contains(&page.status) {
                unauditable_reason(page.url.as_str(), page.header("content-type"), &page.html)
            } else {
                Some(format!("The page returned HTTP {}.", page.status))
            };
            if let Some(reason) = reason {
                page_records.mark_error(page.url.as_str(), &reason)?;
                return Ok(true);
            }
            Ok(false)
        })?;
        if pages.is_empty() && !opts.sitemap_only {
            bail!(
                "no-eligible-pages: None of the submitted URLs returned an auditable HTML page with a successful HTTP response."
            );
        }
        failures += excluded_pages.len();
    }
    page_records.register_pages(&pages, true)?;
    page_records.register_pages(&excluded_pages, false)?;
    if pages.is_empty() && page_records.is_empty() {
        bail!("no-pages: The crawl found no pages to audit");
    }
    progress(
        json!({"phase":"auditing","activity":null,"pages":{"completed":0,"total":pages.len(),"currentUrl":(!pages.is_empty()).then(|| pages.url(0)).transpose()?}}),
    );
    let url = validate_url(&opts.url)?;
    let enabled: Vec<String> =
        serde_json::from_value(config["rules"]["enable"].clone()).unwrap_or_default();
    let disabled: Vec<String> =
        serde_json::from_value(config["rules"]["disable"].clone()).unwrap_or_default();
    let definitions = rule_definitions();
    let active_rules = definitions
        .iter()
        .filter(|rule| {
            (opts.categories.is_empty() || opts.categories.iter().any(|id| id == rule.category))
                && crate::config::is_rule_enabled(rule.id, &enabled, &disabled)
        })
        .collect::<Vec<_>>();
    let active_ids = active_rules
        .iter()
        .map(|rule| rule.id.to_owned())
        .collect::<HashSet<_>>();
    let score_entry = if opts.crawl {
        crate::url_filter::UrlFilter::normalize_with_options(
            url.as_str(),
            &crate::url_filter::UrlFilterOptions::from_crawler_config(&config["crawler"]),
        )
    } else {
        url.as_str().to_owned()
    };
    let mut scoring = scoring::AuditScore::new(&active_rules, opts, score_entry);
    let mut network_profile = crawl_snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.get("networkProfile"))
        .cloned();
    let stored_analysis = config["_runtime"]["storedAnalysis"] == true;
    // A snapshot records the route, never its credentials. Never issue direct
    // follow-up probes or read public status caches for a scoped snapshot.
    let scoped_replay = stored_analysis
        && (network_profile.is_some()
            || config["crawler"]["network_profile"].is_string()
            || crawl_report.get("robotsSimulation").is_some());
    pages.configure(&config["rule_options"], |fetcher| {
        if network_profile.is_none() {
            network_profile = fetcher.network_evidence();
        }
        if !stored_analysis
            && config["crawler"]["network_profile"].is_string()
            && network_profile.is_none()
        {
            bail!("Cannot analyze live pages without the configured network profile");
        }
        configure_fetcher(
            fetcher,
            opts,
            config,
            cancel.clone(),
            scoped_replay || config["_runtime"]["signIn"].is_string(),
        )
    })?;
    let mut external = None;
    let selected = crate::external::Selection {
        anchors: active_ids.contains("links-external-valid"),
        llms: active_ids.contains("geo-llms-txt") && config["_runtime"]["storedAnalysis"] != true,
        same_as: active_ids.contains("schema-entity-id")
            && config["_runtime"]["storedAnalysis"] != true,
    };
    if selected.anchors || selected.llms || selected.same_as {
        let mut external_config = config.clone();
        external_config["_runtime"]["refresh"] = json!(opts.refresh);
        let check = crate::external::prepare_from_source(
            &pages,
            &external_config,
            (opts.crawl, selected),
            cancel.clone(),
            if scoped_replay {
                None
            } else {
                open_link_cache(config)
            },
            &mut progress,
            &budget,
        )?;
        external = Some(check);
    }
    let check_fragments = active_ids.contains("links-broken-fragment");
    if opts.crawl && !stored_analysis {
        let mut last_inventory = crate::sitemap::LastInventory::default();
        let mut missing_url = false;
        let mut server_error = false;
        let mut site = crate::peers::Peers::new()?;
        let filters = crate::url_filter::UrlFilterOptions::from_crawler_config(&config["crawler"]);
        let rendered_discovery = crawl_report["discovery"]["javascript"]["enabled"] == true;
        let sitemap_discovery = crawl_report["discovery"]["sitemap"]["enabled"] == true;
        for index in 0..pages.len() {
            let ordinal = pages.ordinal(index)?;
            let stored = page_records.record(&pages.url(index)?)?;
            let record = stored.as_ref();
            let row = pages.with_context(index, |page| -> Result<_> {
                if let Some(target) = page
                    .attr("link[rel=canonical]", "href")
                    .and_then(|href| page.document_url().join(&href).ok())
                {
                    page_records.set("canonicalTarget", target.as_str(), &Value::Bool(true))?;
                }
                last_inventory.visit_changes(page, |url| {
                    page_records.set("sitemapTarget", url, &Value::Bool(true))
                })?;
                let sources = record
                    .and_then(|row| row["discoverySources"].as_array())
                    .cloned()
                    .unwrap_or_else(|| vec![json!(if page.url == url { "entry" } else { "link" })]);
                let mut row = json!({"url":page.url.as_str(), "title":page.document_title().unwrap_or_default(),
                    "statusCode":page.status, "headers":page.headers, "redirectChain":page.redirect_chain,
                    "discoverySources":sources, "depth":record.and_then(|row| row["depth"].as_u64()).unwrap_or(0)});
                if let Some(ordinal) = ordinal {
                    row["_sonjooBodyOrdinal"] = json!(ordinal);
                    row["_sonjooBodyNonBlank"] = json!(!page.html.trim().is_empty());
                } else {
                    row["html"] = json!(page.html);
                }
                if check_fragments {
                    site.stage_fragments(index, page)?;
                }
                if rendered_discovery {
                    row["_sonjooAnchorPage"] = json!(site.stage_anchors(page)?);
                }
                if index == 0 && sitemap_discovery {
                    row["sitemapDiscovery"] = json!(true);
                }
                Ok(row)
            })??;
            server_error |= row["statusCode"].as_u64().is_some_and(|s| s >= 500);
            site.append(&row, &filters)?;
        }
        for index in 0..pages.len() {
            let mut row = site.get(index)?;
            let mut changed = false;
            let sources = row["discoverySources"]
                .as_array_mut()
                .expect("inventory sources are arrays");
            let url = pages.url(index)?;
            if page_records.get("canonicalTarget", &url)? == true
                && !sources.iter().any(|v| v == "canonical")
            {
                sources.push(json!("canonical"));
                changed = true;
            }
            if page_records.get("sitemapTarget", &url)? == true
                && !sources.iter().any(|v| v == "sitemap")
            {
                sources.push(json!("sitemap"));
                changed = true;
            }
            if changed {
                site.update(index, &row)?;
            }
        }
        page_records.visit_records(|record| {
            let include = if let Some(url) = record["url"].as_str() {
                !matches!(page_records.captured(url)?, Some((_, true)))
                    && page_records.mark_unobserved(url)?
            } else {
                !std::mem::replace(&mut missing_url, true)
            };
            if include {
                let mut page = record;
                page["html"] = json!("");
                page["title"] = json!("");
                site.append(&page, &filters)?;
            }
            Ok(())
        })?;
        if !pages.is_empty() || !page_records.is_empty() {
            let mut first = site.get(0)?;
            first["linkedGraphIncomplete"] = json!(
                list_mode
                    || server_error
                    || !filters.include.is_empty()
                    || !filters.exclude.is_empty()
                    || !filters.exclude_link_selectors.is_empty()
                    || failures > 0
                    || crawl_report["stoppedByDeadline"] == true
                    || crawl_report["notFetched"]
                        .as_array()
                        .is_some_and(|urls| !urls.is_empty())
                    || crawl_report["discovery"]["depthLimited"]
                        .as_u64()
                        .unwrap_or(0)
                        > 0
                    || crawl_report["discovery"]["javascript"]["pagesUnmeasured"]
                        .as_u64()
                        .unwrap_or(0)
                        > 0
                    || crawl_snapshot
                        .as_ref()
                        .is_some_and(|snapshot| snapshot["_frontierPending"] == true
                            || snapshot["_frontier"]
                                .as_array()
                                .is_some_and(|urls| !urls.is_empty()))
            );
            if opts.sitemap_only {
                first["sitemapOnly"] = Value::Bool(true);
            }
            first["linkedGraphEntry"] = if list_mode {
                Value::Null
            } else {
                json!(crate::url_filter::UrlFilter::normalize_with_options(
                    url.as_str(),
                    &filters,
                ))
            };
            site.update(0, &first)?;
        }
        let site = Arc::new(site);
        disk.peers = Some(site.clone());
        pages.attach_site(site);
    } else if opts.crawl && check_fragments {
        // Stored crawls have captured documents but no live discovery inventory.
        let mut site = crate::peers::Peers::new()?;
        for index in 0..pages.len() {
            aborted(&cancel)?;
            pages.with_context(index, |page| site.stage_fragments(index, page))??;
        }
        pages.attach_site(Arc::new(site));
    }
    let cats = category_definitions()
        .iter()
        .filter(|cat| {
            (opts.crawl
                && (opts.categories.is_empty() || opts.categories.iter().any(|id| id == cat.id)))
                || active_rules.iter().any(|rule| {
                    rule.category == cat.id
                        || rule.scoring.is_some_and(|policy| policy.category == cat.id)
                })
        })
        .collect::<Vec<_>>();
    for cat in &cats {
        disk.register(cat.id);
    }
    let cli_progress = config["_runtime"]["cliProgress"] == true;
    let detailed_page_progress = config["_runtime"]["compactPageProgress"] != true;
    let rules_override = &config["rules"]["override"];
    let mut rule_coverage = RuleCoverage::new(definitions.len(), Some(active_ids.len()));
    let regex_memory = crate::custom::reserve_regex(&config["custom"], &budget)?;
    let mut custom = crate::custom::CustomRunner::new(&config["custom"])?;
    let mut extracted = None;
    let mut extraction_space = EXTRACTION_SPOOL_BYTES;
    let mut last_category_update = None;
    let page_count = pages.len();
    let check_security_txt = active_ids.contains(rules::security_txt::ID);
    let mut disclosure_origins = crate::resource::Distinct::default();
    let mut slash_pairs = (config["crawler"]["check_slash_variants"] == true)
        .then(diagnostics::slash_pairs::Pairs::default);
    let compare_crawlers =
        !stored_analysis && config["crawler"]["compare_crawler_responses"] == true;
    // Discovery evidence belongs to the collection, even when analyze uses
    // different rules or does not launch a browser.
    let filters = if stored_analysis && page_count > 0 {
        pages.filters(0).clone()
    } else {
        crate::url_filter::UrlFilterOptions::from_crawler_config(&config["crawler"])
    };
    let exclusions = crate::url_filter::UrlFilter::new(filters.clone())?;
    let rendered_discovery = crawl_report["discovery"]["javascript"]["enabled"] == true;
    let mut missing_rendered = 0usize;
    let mut excluded_count = 0usize;
    let mut excluded_examples = Vec::new();
    // A worker's simulated policy is not the live robots evidence retained
    // on a page. Do not send follow-up probes outside that worker policy.
    let diagnostic_skip = if opts.staging {
        Some("staging")
    } else if crawl_report.get("robotsSimulation").is_some()
        || config["crawler"]["robots_simulation"].is_object()
    {
        Some("robots-simulation")
    } else if crawl_report["stoppedByDeadline"] == true {
        Some("deadline")
    } else if ["rateLimitedHosts", "abandonedHosts"].iter().any(|key| {
        crawl_report[*key]
            .as_array()
            .is_some_and(|hosts| !hosts.is_empty())
    }) {
        Some("host-rate-limited")
    } else {
        None
    };
    let mut amp_samples = Vec::new();
    let mut amp_total = 0usize;
    let mut robots_report = None;
    let mut comparisons = Vec::<Value>::new();
    let mut comparison_requests = diagnostics::MAX_REQUESTS;
    let mut comparison_origin = None;
    let mut comparison_deadline = None;
    let audit_agent = config["crawler"]["user_agent"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(crate::AUDIT_USER_AGENT);
    let check_robots =
        !stored_analysis && (compare_crawlers || active_ids.contains("technical-robots-txt-valid"));
    // Stage graph input and the first sitemap observation while the page is
    // decoded for rules. Link resolution still needs the complete index.
    let mut sitemap = None;
    let site_filters = (page_count > 0).then(|| pages.filters(0).clone());
    let normalize = |url: &str| {
        site_filters.as_ref().map_or_else(
            || url.to_owned(),
            |filters| crate::url_filter::UrlFilter::normalize_with_options(url, filters),
        )
    };
    let mut link_index = (opts.crawl && !stored_analysis)
        .then(crate::site::LinkIndex::new)
        .transpose()?;
    let mut browser_coverage = BrowserCoverage::default();
    let mut active_ids = Some(active_ids);
    for i in 0..page_count {
        let _work = budget.acquire("rules and scoring", 16 * 1024 * 1024)?;
        pages.with_context_mut(i, |page| -> Result<()> {
            aborted(&cancel)?;
            progress(
                json!({"activity":null,"lastCheckedCategory":null,"pages":{"completed":i,"total":page_count,"currentUrl":page.url.as_str()}}),
            );
            if let Some(index) = &mut link_index {
                index.record(i, page, &normalize)?;
            }
            if sitemap.is_none() {
                sitemap = sitemap_coverage(page);
            }
            // Only the current page needs the rule selection during evaluation.
            if let Some(check) = &external {
                page.external_link_check = Arc::new(check.page(page)?);
            }
            page.active_rule_ids = active_ids.take();
            page.expects_rendered_document = opts.measure_cwv;
            let security_txt = check_security_txt.then(|| {
                let source = page.document_url();
                rules::security_txt::observe(page, &source, config, opts, &mut disclosure_origins)
            }).transpose()?;
            if let Some(pairs)=&mut slash_pairs {pairs.observe(page);}
            if opts.crawl && !list_mode && exclusions.has_link_rules() {
                let mut record = |url: url::Url, el: scraper::ElementRef<'_>, source:&str| {
                    if let Some(selector)=exclusions.excluded_by(el) {
                        excluded_count+=1;
                        if excluded_examples.len()<25 {
                            excluded_examples.push(json!({"from":diagnostics::evidence_url(&page.url),"target":diagnostics::evidence_url(&url),"source":source,"selector":selector}));
                        }
                    }
                };
                if rendered_discovery {
                    for (url,el) in page.raw_discovery_elements(){record(url,el,"html");}
                } else {
                    for (link,el) in page.links_with_elements(){
                        if link.is_internal && let Ok(url)=url::Url::parse(&link.href){record(url,el,"html");}
                    }
                }
                if page.crawl_rendered_links.is_some()
                    && !page.visit_rendered_anchors(|url,el|{record(url,el,"rendered");Ok(())})? {
                    missing_rendered += 1;
                }
            }
            if check_robots && robots_report.is_none() {
                robots_report = Some(diagnostics::robots_report(page));
            }
            if let Some(filter) = compare_crawlers.then_some(&exclusions).filter(|_| {
                page.collect_tls && diagnostic_skip.is_none() && (200..300).contains(&page.status)
                    && comparisons.len() < diagnostics::MAX_PAGES
                    && comparisons.last().is_none_or(|sample| sample["hostRateLimited"] != true)
            }) {
                let origin = page.document_url().origin();
                if *comparison_origin.get_or_insert_with(|| origin.clone()) == origin {
                    let now = Instant::now();
                    let deadline = *comparison_deadline.get_or_insert(now + Duration::from_secs(12));
                    let deadline = page.fetcher.crawl_deadline.map_or(deadline, |end| end.min(deadline));
                    comparisons.push(diagnostics::compare(
                        page, filter, deadline, opts.timeout, audit_agent, config["crawler"]["comparison_agents"].as_array().map(Vec::as_slice).unwrap_or_default(), &mut comparison_requests,
                    ));
                    page.check_parser_memory()?;
                    aborted(&cancel)?;
                }
            }
            let mut rows = run_rules(
                page,
                opts,
                &active_rules,
                security_txt,
                cli_progress,
                &mut last_category_update,
                &mut progress,
            )?;
            if opts.crawl {
                for (target, response) in page.link_responses.get_mut().drain() {
                    page_records.set("probe", &target, &response)?;
                }
                if let Some(observations) = page.external_link_check["results"].as_object() {
                    for (target, response) in observations {
                        page_records.set("externalProbe", target, response)?;
                    }
                }
                page_records.set("httpResponse", page.url.as_str(), &json!({"status":page.status,"redirectChain":page.redirect_chain}))?;
            }
            let trusted_render = page.rendered_document_url()
                .is_some_and(|rendered| rendered.origin() == page.document_url().origin());
            browser_coverage.record(page, trusted_render);
            let rendered_block = trusted_render && rows.iter()
                .find(|(rule, _)| rule.id == "js-noindex-mismatch")
                .and_then(|(_, row)| row["details"]["renderedHasNoindex"].as_bool())
                .unwrap_or_else(|| page.rendered_html.as_deref().is_some_and(|html| {
                    rules::group4::dom_robots_directives(&scraper::Html::parse_document(html))[0]
                }));
            if opts.crawl && rendered_block {page_records.set("renderedBlock",page.url.as_str(),&Value::Bool(true))?;}
            let page_applicable = scoring.page(page, opts, trusted_render, rendered_block);
            for (rule, row) in &mut rows {
                if rule.id == "technical-amp-pairing" {
                    // Preserve diagnostics even when aggregation selects a different pairing row.
                    for key in ["officialValidator", "observedAmpValidator"] {
                        let validation = &row["details"][key];
                        if !validation.is_object() { continue; }
                        amp_total += 1;
                        if amp_samples.len() < 25 {
                            amp_samples.push(validation.clone());
                        } else if validation["status"] != "PASS"
                            && let Some(slot) = amp_samples.iter_mut().find(|item| item["status"] == "PASS")
                        {
                            *slot = validation.clone();
                        }
                    }
                }
                if rule.id == "images-broken"
                    && let Some(urls) = row["details"].as_object_mut().and_then(|d| d.remove("verifiedImages"))
                    && opts.crawl
                {
                    page_records.set("images", page.url.as_str(), &urls)?;
                }
                if opts.crawl && rule.id == "content-duplicate-exact"
                    && let Some(key) = page.comparable_text.take() {
                    page_records.set("comparison", page.url.as_str(), &json!(hex::encode(key)))?;
                }
                if opts.crawl && rule.id == "content-duplicate-near"
                    && let Some(peer) = row["details"]["mostSimilarUrl"].as_str() {
                    page_records.set("similar", page.url.as_str(), &json!(peer))?;
                }
                scoring.record(rule, row, page_applicable);
            }
            scoring.end_page()?;
            let fields = custom.observe_page(page);
            if !fields.is_empty() {
                aborted(&cancel)?;
                let url = page.url.as_str();
                for (id, record) in crate::custom::CustomRunner::matched_pages(url, &fields) {
                    let data = extraction_record(&record, &mut extraction_space)?;
                    disk.lists.append_encoded(&format!("extract:{id}"), &data, false)?;
                }
                let fields = Value::Array(fields);
                if opts.crawl {
                    let data = extraction_record(&fields, &mut extraction_space)?;
                    page_records.set_encoded("extraction", url, &data)?;
                } else {
                    extracted = Some(fields);
                }
            }
            active_ids = page.active_rule_ids.take();
            page.check_parser_memory()?;
            if let Some(peers) = &page.peers { peers.check()?; }
            if let Some(bodies) = &page.crawl_bodies {
                bodies.check()?;
            }
            let recent = detailed_page_progress.then(|| {
                rows.iter()
                    .rev()
                    .take(50)
                    .rev()
                    .map(|(rule, row)| json!({
                        "ruleId": rule.id, "ruleName": rule.name, "status": row["status"], "message": row["message"],
                        "advisory": row["advisory"] == true,
                    }))
                    .collect::<Vec<_>>()
            });
            for (rule, row) in rows {
                rule_coverage.record(&row);
                disk.record(rule.category, row, rules_override, &opts.url)?;
            }
            let mut update = json!({
                "phase": "auditing",
                "pages": {"completed": i + 1, "total": page_count, "currentUrl": page.url.as_str()},
            });
            if let Some(recent) = recent {
                let category_updates = cats
                    .iter()
                    .map(|cat| {
                        let mut value = scoring.category_report(cat.id, None);
                        value["categoryName"] = json!(cat.name);
                        value["pages"] = json!(i + 1);
                        value
                    })
                    .collect();
                update["categories"] = Value::Array(category_updates);
                update["recentRules"] = Value::Array(recent);
            }
            update["activity"] = Value::Null;
            update["lastPageAt"] = json!(now());
            progress(update);
            Ok(())
        })??;
    }
    let mut missing_routes = Vec::new();
    if let Some(prefixes) = config["crawler"]["missing_route_prefixes"]
        .as_array()
        .filter(|v| !v.is_empty())
        && !stored_analysis
        && !list_mode
        && opts.crawl
        && !opts.sitemap_only
        && page_count > 0
        && diagnostic_skip.is_none()
        && !config["crawler"]["network_profile"].is_string()
        && config["_runtime"]["signIn"].is_null()
        && !comparisons.iter().any(|v| v["hostRateLimited"] == true)
    {
        missing_routes = pages.with_context(0, |page| {
            if page.collect_tls && page.url.origin() == page.document_url().origin() {
                diagnostics::missing_routes(
                    page,
                    prefixes,
                    &exclusions,
                    audit_agent,
                    &mut comparison_requests,
                )
            } else {
                vec![]
            }
        })?;
    }
    let slash_report = if let Some(pairs) = slash_pairs
        && page_count > 0
    {
        Some(pages.with_context(0, |entry| {
            pairs.finish(
                entry,
                &exclusions,
                audit_agent,
                diagnostic_skip.or_else(|| {
                    if stored_analysis
                        || list_mode
                        || config["_runtime"]["signIn"].is_string()
                        || !entry.collect_tls
                        || config["crawler"]["network_profile"].is_string()
                    {
                        Some("probe-unavailable")
                    } else if comparisons.iter().any(|s| s["hostRateLimited"] == true) {
                        Some("host-rate-limited")
                    } else {
                        None
                    }
                }),
            )
        })?)
    } else {
        None
    };
    // Fresh audits own the response memo. Report assembly reads captured evidence.
    if owns_fetcher {
        pages.release_cached_responses();
    }
    progress(json!({"activity":"Preparing the report…","lastCheckedCategory":null}));
    if let Some(rule) = active_rules.iter().find(|rule| rule.id == "redirect-loop") {
        page_records.visit_records(|record| {
            if record["redirectLoop"] != true {
                return Ok(());
            }
            if let (Some(url), Some(chain)) =
                (record["url"].as_str(), record["redirectChain"].as_array())
            {
                let mut finding = rules::group1::redirect_loop_result(chain);
                finding["details"]["pageUrl"] = json!(url);
                scoring.record_redirect(rule, &mut finding);
                scoring.end_page()?;
                rule_coverage.record(&finding);
                disk.record(rule.category, finding, rules_override, &opts.url)?;
            }
            Ok(())
        })?;
    }
    if page_count != 0 && page_records.blocked != 0 {
        pages.with_context(0, |entry| {
            let origin = entry.document_url();
            let robots = entry
                .robots_txt
                .as_deref()
                .map(|text| (origin.as_ref(), text));
            scoring.finish(opts, &page_records, failures, robots)
        })??;
    } else {
        scoring.finish(opts, &page_records, failures, None)?;
    }
    let recorded_page_limit = !stored_analysis
        || crawl_snapshot.as_ref().is_some_and(|snapshot| {
            snapshot["nativeOptions"]["maxPages"].is_number()
                || snapshot["options"]["maxPages"].is_number()
        });
    let collection_incomplete = scoring.note_crawl_limit(
        crawl_snapshot.as_ref(),
        &crawl_report,
        recorded_page_limit && page_records.len().max(pages.len()) >= opts.max_pages,
    );
    let mut results = Vec::with_capacity(cats.len());
    for cat in cats {
        let value = scoring.category_report(cat.id, Some(Vec::new()));
        if cli_progress && !opts.crawl && active_rules.iter().any(|rule| rule.category == cat.id) {
            progress(
                json!({"event":"category-complete", "categoryId":cat.id, "categoryName":cat.name, "result":value}),
            );
        }
        results.push(value);
    }
    if opts.crawl || pages.len() != 1 {
        disk.covered = Some(Box::new(super::spooled::Covered::write(|emit| {
            if !opts.crawl || page_records.is_empty() {
                for index in 0..pages.len() {
                    emit(&pages.url(index)?)?;
                }
            } else {
                page_records.visit_urls(emit)?;
            }
            Ok(())
        })?));
    }
    let mut result = json!({"schemaVersion":4,"url":opts.url,"categoryResults":results,"timestamp":now(),"crawledPages":if opts.crawl&&!list_mode&&!page_records.is_empty(){page_records.len()}else{pages.len()},"run":opts.profile(),"coverage":{"pages":null,"detail":"per-page"},"completionState":if failures>0||collection_incomplete{"completed-with-gaps"}else{"completed"}});
    result["coverage"]["browser"] = browser_coverage.report(opts.measure_cwv, page_count);
    if opts.crawl || opts.mobile {
        let enabled = opts.mobile && opts.measure_cwv;
        result["coverage"]["mobile"] = browser_coverage.mobile_report(enabled, &crawl_report);
        if enabled && opts.crawl {
            result["coverage"]["mobilePageLimit"] = json!(opts.mobile_budget);
        }
    }
    if disk.covered.is_none() {
        result["coverage"]["pages"] = json!([pages.url(0)?]);
    }
    let mut scope = Vec::new();
    if let Some(profile) = network_profile {
        scope.push(if profile["authenticated"] == true {
            "Authenticated session"
        } else {
            "Custom request profile"
        });
        scope.push(if profile["route"] == "socks5" {
            "SOCKS5 route"
        } else {
            "Direct route"
        });
        result["run"]["networkProfile"] = profile;
    }
    if let Some(simulation) = crawl_report.get("robotsSimulation") {
        scope.push("Local robots.txt simulation");
        result["run"]["robotsSimulation"] = simulation["simulated"].clone();
    }
    if scoped_replay {
        scope.push("Offline analysis of stored pages");
    }
    if opts.staging
        || crawl_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot["nativeOptions"]["staging"] == true)
    {
        scope.push("Staging");
    }
    let scripts: Vec<_> = config["custom"]["extract"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|rule| rule["method"] == "javascript")
        .collect();
    if !scripts.is_empty() {
        result["run"]["javascriptExtraction"] = json!(scripts);
    }
    let rendering_profile = if opts.crawl {
        crawl_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.get("renderingProfile"))
            .cloned()
    } else if opts.measure_cwv {
        crate::browser::RenderingProfile::from_config(config)?.evidence(opts.timeout)
    } else {
        None
    };
    if let Some(profile) = rendering_profile {
        if profile["interactions"].is_array() {
            scope.push("Authorized browser interactions");
        }
        result["run"]["renderingProfile"] = profile;
    }
    if !scope.is_empty() {
        result["run"]["evidenceScope"] = json!(format!(
            "{}. Not public crawler evidence.",
            scope.join(", ")
        ));
    }

    // A snapshot records the scope that was crawled. A caller analyzing it
    // with another configuration cannot retroactively change that scope.
    let depth = match &crawl_snapshot {
        Some(snapshot) if opts.crawl && !list_mode => snapshot["maxDepth"]
            .as_u64()
            .or_else(|| snapshot["config"]["crawler"]["max_depth"].as_u64())
            .map(usize::try_from)
            .transpose()?,
        Some(_) => None,
        None => opts.crawl_depth_limit(config),
    };
    if let Some(depth) = depth {
        result["run"]["maxDepth"] = json!(depth);
    }
    scoring.publish(&mut result);
    result["scoreHeadline"] = crate::reports::score_headline(&result);
    if let Some((complete, gaps)) = sitemap {
        result["coverage"]["sitemapComplete"] = json!(complete);
        if let Some(gaps) = gaps {
            result["coverage"]["sitemapGaps"] = Value::Array(gaps);
        }
    }
    if opts.crawl {
        let discovery = crawl_report.get("discovery");
        result["run"]["discoverSitemaps"] = json!(
            discovery
                .and_then(|coverage| coverage["sitemap"]["enabled"].as_bool())
                .unwrap_or(false)
        );
        if let Some(discovery) = discovery {
            result["run"]["discoverJavascript"] = discovery["javascript"]["enabled"].clone();
            result["coverage"]["discovery"] = discovery.clone();
        }
        result["extras"] = json!({});
        if let Some(index) = link_index {
            let _graph = budget.acquire("Link Score tile and files", 10 * 1024 * 1024)?;
            let scores = crate::site::link_scores(index)?;
            if scores.len != 0 {
                result["extras"] = json!({"linkScores":null,"linkScoreSummary":scores.summary});
                disk.scores = Some(scores);
            }
        }
        result["extras"]["crawl"] = crawl_report.clone();
        result["coverage"]["attempted"] = json!(attempted);
        result["coverage"]["measured"] = json!(pages.len());
        let not_fetched = crawl_report["notFetched"].as_u64().unwrap_or(0);
        let rate_limited = crawl_report["rateLimitedPages"].as_u64().unwrap_or(0);
        result["coverage"]["failed"] =
            json!((failures as u64).saturating_sub(not_fetched + rate_limited));
        result["coverage"]["notFetched"] = json!(not_fetched);
        result["coverage"]["rateLimited"] = json!(rate_limited);
        if crawl_snapshot.is_some() {
            let extractions = custom
                .unavailable_extractions()
                .map(|value| (&mut custom, value));
            let _inventory = budget.acquire("Explorer inventory", 4 * 1024 * 1024)?;
            if config["_runtime"]["captureMiB"].is_number() {
                result["coverage"]["privateCaptures"] = json!(true);
            }
            if config["crawler"]["record_text"] == true {
                result["coverage"]["textAnalysis"] = json!(true);
            }
            page_records.set(
                "externalEnabled",
                "",
                &json!(external.is_some() && config["external_links"]["enabled"] != false),
            )?;
            let mut inventory = crate::explorer::capture_from_source(
                opts,
                &pages,
                &excluded_pages,
                &page_records,
                &result["coverage"],
                normalize,
                extractions,
            )?;
            if let Some(scores) = &disk.scores {
                inventory.attach_scores(scores)?;
            }
            if let Some(depth) = depth {
                inventory.header["scope"]["maxDepth"] = json!(depth);
            }
            if opts.sitemap_only {
                result["extras"]["crawl"]["sitemapAudit"] =
                    inventory.header["sitemapAudit"].clone();
                if inventory.header["sitemapAudit"]["unknown"] != 0
                    || result["coverage"]["discovery"]["sitemap"]["outOfScopeEntries"]
                        .as_u64()
                        .unwrap_or(0)
                        > 0
                    || result["coverage"]["discovery"]["sitemap"]["complete"] != true
                {
                    result["completionState"] = json!("completed-with-gaps");
                }
            }
            result["extras"]["crawlIndex"] = inventory.header.clone();
            disk.inventory = Some(Box::new(inventory));
        }
        if !pages.is_empty() {
            result["run"]["crawlFilters"] = json!(pages.filters(0));
        }
    } else {
        pages.with_context(0, |page| {
            result["page"] = snapshot(page);
            crate::explorer::single_metadata(page, &mut result["page"]);
            result["page"]["responseStatus"] = json!(page.status);
            result["page"]["documentUrl"] = json!(page.document_url());
            if let Some(fields) = extracted.take() {
                result["page"]["customExtraction"] = fields;
            }
        })?;
        result.as_object_mut().unwrap().remove("completionState");
    }
    if let Some(external) = external
        .as_ref()
        .map(crate::external::Checks::summary)
        .transpose()?
        .flatten()
    {
        if !result["extras"].is_object() {
            result["extras"] = json!({});
        }
        result["extras"]["externalLinks"] = external;
    }
    if amp_total > 0 {
        result["extras"]["ampValidation"] = json!({"total":amp_total,"samples":amp_samples});
    }
    if !missing_routes.is_empty() {
        result["extras"]["missingRoutes"] = json!(missing_routes);
    }
    if let Some(pairs) = slash_report {
        result["extras"]["slashVariants"] = json!(pairs);
    }
    if opts.crawl && !list_mode && exclusions.has_link_rules() {
        result["extras"]["linkExclusions"] = json!({"selectors":filters.exclude_link_selectors,"missingRenderedPages":missing_rendered,"occurrences":excluded_count,"examples":excluded_examples});
    }
    if let Some(robots) = robots_report {
        result["extras"]["robotsDiagnostics"] = robots;
    }
    if compare_crawlers {
        let state = if comparisons.iter().all(|sample| {
            matches!(
                sample["state"].as_str(),
                Some("unmeasured" | "robots-unavailable")
            )
        }) {
            "unmeasured"
        } else if comparisons
            .iter()
            .all(|sample| sample["state"] == "complete")
            && !comparisons
                .iter()
                .any(|sample| sample["hostRateLimited"] == true)
        {
            "complete"
        } else {
            "partial"
        };
        result["extras"]["crawlerResponseComparison"] = json!({
            "mode":"simulated-user-agent",
            "state":state,
            "requestLimit":diagnostics::MAX_REQUESTS,
            "pageLimit":diagnostics::MAX_PAGES,
            "skippedReason":if diagnostic_skip.is_some() { diagnostic_skip }
                else if comparisons.iter().any(|sample| sample["hostRateLimited"] == true) { Some("host-rate-limited") }
                else if comparisons.is_empty() { Some("no-eligible-page") }
                else { None },
            "pages":comparisons
        });
    }
    let custom_results = custom.into_results();
    drop(regex_memory);
    if let Some(custom_results) = custom_results {
        if !result["extras"].is_object() {
            result["extras"] = json!({});
        }
        result["extras"]["custom"] = custom_results;
    }
    if let Some(question) = opts.question.as_deref() {
        let mut entry = None;
        for index in 0..pages.len() {
            let address = pages.url(index)?;
            if address == url.as_str()
                || address
                    == crate::url_filter::UrlFilter::normalize_with_options(
                        &opts.url,
                        pages.filters(index),
                    )
            {
                entry = Some(index);
                break;
            }
        }
        result["extras"]["aeo"] = if let Some(index) = entry {
            pages.with_context(index, |page| aeo::assess(question, &opts.url, Some(page)))?
        } else {
            aeo::assess(question, &opts.url, None)
        };
    }
    for (key, setting, effective, ceil) in [
        ("concurrency", "concurrency", opts.concurrency as f64, true),
        ("timeout", "timeout_ms", opts.timeout as f64, false),
    ] {
        if (opts.crawl || key == "timeout")
            && config["crawler"][setting].as_f64().is_some_and(|raw| {
                raw.fract() != 0. && (if ceil { raw.ceil() } else { raw.trunc() }) == effective
            })
        {
            result["run"][key] = config["crawler"][setting].clone();
        }
    }
    result["run"]["ciPolicy"] = config["ci"].clone();
    result["run"]["ruleOverrides"] = config["rules"]["override"].clone();
    result["run"]["enableRules"] = config["rules"]["enable"].clone();
    result["run"]["disableRules"] = config["rules"]["disable"].clone();
    let mut changed = json!({});
    if let Some(overrides) = config["rule_options"].as_object() {
        for (id, options) in overrides {
            let defaults = crate::config::effective_rule_options(&json!({}), id);
            if let Some(options) = options.as_object() {
                for (key, value) in options {
                    if defaults.get(key).is_some_and(|d| d != value) {
                        if !changed[id].is_object() {
                            changed[id] = json!({});
                        }
                        changed[id][key] = value.clone();
                    }
                }
            }
        }
    }
    if !changed.as_object().unwrap().is_empty() {
        result["run"]["ruleOptions"] = changed;
    }
    if !warnings.is_empty() {
        result["warnings"] = json!(warnings);
    }
    result["ruleCoverage"] = rule_coverage.finish();
    disk.finish(result)
}

#[cfg(test)]
mod result_sink_tests {
    use super::*;

    #[test]
    fn response_checks_use_javascript_whitespace_without_rewriting_the_body() {
        let url = "https://example.test/";
        assert!(unauditable_reason(url, Some("text/html"), "\u{feff}\t\u{00a0}").is_some());
        assert_eq!(
            unauditable_reason(
                url,
                Some("\u{feff}TEXT/HTML\u{2028}; charset=utf-8"),
                "\u{85}"
            ),
            None
        );
    }

    #[test]
    fn spooled_analysis_resolves_forward_links_and_keeps_first_sitemap_evidence() -> Result<()> {
        let opts = AuditOptions {
            url: "https://example.test/".into(),
            categories: vec!["crawl".into()],
            crawl: true,
            ..Default::default()
        };
        let mut config = crate::config::default_config();
        config["rules"]["enable"] = json!(["crawl-canonical-form-drift"]);
        config["external_links"]["enabled"] = false.into();
        let mut pages = [
            Context::from_html(&opts.url, r#"<a href="/next">Next</a>"#),
            Context::from_html("https://example.test/next", r#"<a href="/last">Last</a>"#),
            Context::from_html("https://example.test/last", "Last"),
        ];
        let gaps = json!([{"url":"https://example.test/broken.xml","reason":"timeout"}]);
        pages[1].sitemap_inventory = Some(Arc::new(json!({"complete":false,"gaps":gaps})));
        pages[2].sitemap_inventory = Some(Arc::new(json!({"complete":true})));
        let expected = crate::site::link_score_summary(&pages);
        assert_eq!(expected["linkScoreSummary"]["pages"], 3);
        let mut spool = PageSpool::new()?;
        for page in pages {
            spool.append(page)?;
        }
        let collected = SpoolCollected {
            attempted: spool.len(),
            pages: spool,
            failures: 0,
            crawl_report: json!({}),
            page_records: crate::crawl_inventory::Inventory::new()?,
            crawl_snapshot: None,
        };
        let report = analyze_spooled_contexts(&opts, &config, collected, Arc::default(), |_| {})?
            .into_value()?;
        assert_eq!(report["coverage"]["sitemapComplete"], false);
        assert_eq!(report["coverage"]["sitemapGaps"], gaps);
        assert_eq!(report["extras"]["linkScores"], expected["linkScores"]);
        assert_eq!(
            report["extras"]["linkScoreSummary"],
            expected["linkScoreSummary"]
        );
        Ok(())
    }

    #[test]
    fn extraction_spool_refuses_overflow_without_partial_records() -> Result<()> {
        let record = json!({"url":"https://example.test/","values":["a\nb","آ"]});
        let mut space = serde_json::to_string(&record)?.len();
        let data = extraction_record(&record, &mut space)?;
        assert_eq!(space, 0);
        let mut lists = crate::engine::Lists::default();
        lists.append_encoded("extract:0", &data, false)?;
        assert!(extraction_record(&record, &mut space).is_err());
        let mut seen = Vec::new();
        lists.visit("extract:0", usize::MAX, |v| {
            seen.push(v);
            Ok(())
        })?;
        assert_eq!(seen, vec![record]);
        Ok(())
    }

    #[test]
    fn indexed_evidence_round_trips_across_batches() -> Result<()> {
        let mut peers = crate::peers::Peers::new()?;
        let url = |i| format!("https://example.test/{i:03}");
        for i in (0..150).rev() {
            peers.append(&json!({"url":url(i)}), &Default::default())?;
        }
        let hits = peers.matching(
            "fixture",
            "same",
            |_| Some("same".into()),
            &url(0),
            crate::peers::Comparison::Content,
        )?;
        assert!(hits.list.is_some());
        let mut spool = DiskRows::new(&crate::config::default_config())?;
        spool.peers = Some(Arc::new(peers));
        spool.register("content");
        spool.record("content",json!({"ruleId":"content-duplicate-exact","status":"fail","message":"x","score":0,"details":{"pageUrl":url(0),"duplicateUrls":hits.evidence()}}),&Value::Null,&url(0))?;
        let audit =
            spool.finish(json!({"url":url(0),"crawledPages":150,"categoryResults":[{"categoryId":"content","results":[]}]}))?;
        let mut bytes = Vec::new();
        crate::reports::write_spooled_audit_raw(&audit, &mut bytes)?;
        let report: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(
            report["categoryResults"][0]["results"][0]["details"]["duplicateUrls"],
            json!((1..150).map(url).collect::<Vec<_>>())
        );
        let tmp = tempfile::tempdir()?;
        let store = crate::storage::Store::at(tmp.path().join("audit.db"))?;
        let id = store.save_spooled_with(&audit, "test", None, None)?;
        assert_eq!(audit.into_value()?, report);
        let saved = store
            .indexed_rule_pages(&id, "content-duplicate-exact", None, None, 1, 0)?
            .unwrap();
        assert_eq!(
            saved["pages"][0]["details"],
            report["categoryResults"][0]["results"][0]["details"]
        );
        Ok(())
    }

    #[test]
    fn global_evidence_streams_in_observation_order_after_save() -> Result<()> {
        let opts = AuditOptions {
            url: "https://example.test/0".into(),
            categories: vec!["crawl".into()],
            crawl: true,
            ..Default::default()
        };
        let mut config = crate::config::default_config();
        let canonical = "crawl-canonical-form-drift";
        let incoming = "crawl-hreflang-incoming-conflict";
        config["rules"]["enable"] = json!([canonical, incoming]);
        config["external_links"]["enabled"] = false.into();
        let prefix = "example-host.".repeat(15);
        let mut hosts = Vec::new();
        let mut conflicts = Vec::new();
        let mut pages = Vec::new();
        for n in (0..48).rev() {
            let host = format!("{prefix}h{n}.test");
            let code = format!("x-{prefix}{n}");
            let url = format!("https://example.test/{n}");
            let html = format!(
                r#"<link rel="canonical" href="https://{host}/"><link rel="alternate" href="/0" hreflang="{code}">"#
            );
            hosts.push(host);
            if n > 0 {
                conflicts.push(json!({"hreflang":code,"sources":[url]}));
            }
            pages.push(Context::from_html(&url, &html));
        }
        let collected = Collected {
            attempted: pages.len(),
            pages,
            ..Default::default()
        };
        let staged = analyze_contexts_with_rows(
            &opts,
            &config,
            collected.try_into()?,
            Arc::default(),
            |_| {},
            false,
        )?;
        let mut bytes = Vec::new();
        crate::reports::write_spooled_audit(&staged, &mut bytes)?;
        assert!(!bytes.contains(&b'\n'));
        let report: Value = serde_json::from_slice(&bytes)?;
        let mut compressed = Vec::new();
        crate::reports::write_gzip_json(&mut compressed, |out| {
            crate::reports::write_spooled_audit_compact(&staged, out)
        })?;
        let decoded: Value =
            serde_json::from_reader(flate2::read::GzDecoder::new(&compressed[..]))?;
        assert!(decoded["reportSummary"].is_object());
        assert_eq!(decoded, report);
        let rows = report["categoryResults"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["categoryId"] == "crawl")
            .unwrap()["results"]
            .as_array()
            .unwrap();
        let tmp = tempfile::tempdir()?;
        let store = crate::storage::Store::at(tmp.path().join("audit.db"))?;
        let id = store.save_spooled_with(&staged, "test", None, None)?;
        let (file, _) = store.spool_json_report(&id)?.unwrap();
        let exported: Value = serde_json::from_reader(std::io::BufReader::new(file))?;
        assert_eq!(report["reportSummary"], exported["result"]["reportSummary"]);
        assert_eq!(
            exported["result"]["scoreHeadline"],
            crate::reports::score_headline(&report)
        );
        for rule in [canonical, incoming] {
            let row = rows
                .iter()
                .find(|r| r["ruleId"] == rule && r["details"]["pageUrl"] == opts.url)
                .unwrap();
            let saved = store
                .indexed_rule_pages(&id, rule, None, Some(&opts.url), 1, 0)?
                .unwrap();
            assert_eq!(saved["pages"][0]["details"], row["details"]);
            assert_eq!(saved["pages"][0]["message"], row["message"]);
            if rule == canonical {
                let label = format!("hostnames {}", hosts.join(", "));
                assert_eq!(row["details"]["issues"], json!([label]));
                assert_eq!(row["message"], format!("Canonicals disagree on {label}"));
            } else {
                assert_eq!(row["details"]["conflicts"], json!(conflicts));
                assert_eq!(row["scoringRole"], "measured");
            }
        }
        Ok(())
    }

    #[test]
    fn staged_and_complete_reports_agree() {
        let opts = AuditOptions {
            url: "https://example.test/".into(),
            crawl: true,
            ..Default::default()
        };
        let mut config = crate::config::default_config();
        config["rules"]["enable"] = json!(["core-title-present", "core-h1-present"]);
        config["rules"]["override"]["core-h1-present"] = json!({"priority":"high","fail_ci":true});

        let collect = || {
            let pages = vec![
                Context::from_html(
                    &opts.url,
                    "<title>Entry</title><h1>Entry</h1><a href='/other'>Other</a>",
                ),
                Context::from_html("https://example.test/other", "<title>Other</title>"),
            ];
            Collected {
                attempted: pages.len(),
                pages,
                ..Default::default()
            }
        };
        let mut complete =
            analyze_contexts_configured(&opts, &config, collect(), Arc::default(), |_| {}).unwrap();
        let staged = analyze_contexts_with_rows(
            &opts,
            &config,
            collect().try_into().unwrap(),
            Arc::default(),
            |_| {},
            false,
        )
        .unwrap();
        let mut serialized = Vec::new();
        crate::reports::write_spooled_audit_raw(&staged, &mut serialized).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&serialized).unwrap(),
            staged.to_value().unwrap()
        );
        complete["timestamp"] = staged.header["timestamp"].clone();
        let findings = complete["categoryResults"][0]["results"]
            .as_array()
            .unwrap();
        assert_eq!(findings.len(), 4);
        assert!(findings.iter().any(|finding| {
            finding["ruleId"] == "core-h1-present"
                && finding["overridden"] == json!({"priority":"high","failCi":true})
        }));
        assert_eq!(staged.to_value().unwrap(), complete);
        assert_eq!(staged.header["categoryResults"][0]["results"], json!([]));
        assert_eq!(staged.into_value().unwrap(), complete);

        let supplied = analyze_contexts_configured(
            &AuditOptions {
                crawl: false,
                ..opts.clone()
            },
            &config,
            collect(),
            Arc::default(),
            |_| {},
        )
        .unwrap();
        assert_eq!(
            supplied["coverage"]["pages"],
            json!([opts.url, "https://example.test/other"])
        );
    }

    #[test]
    fn staged_architecture_matches_archived_link_evidence() {
        use crate::explorer::architecture::{Architecture, Query};

        let entry = "https://example.test/";
        let target = "https://example.test/unknown";
        let config = crate::config::default_config();
        let mut rows = DiskRows::new(&config).unwrap();
        rows.register("links");
        for (advisory, status) in [(true, 404), (false, 410)] {
            rows.record(
                "links",
                json!({"ruleId":"links-broken-internal","status":"fail","advisory":advisory,
                    "details":{"pageUrl":entry,"brokenLinks":[{"href":target,"statusCode":status}]}}),
                &Value::Null,
                entry,
            )
            .unwrap();
        }
        let report = rows
            .finish(json!({
                "url":entry,
                "categoryResults":[{"categoryId":"links","results":[]}],
                "coverage":{"attempted":2,"measured":1,"detail":"per-page"},
                "extras":{
                    "crawlIndex":{
                        "scope":{"mode":"linked","entry":entry},
                        "rows":[{"url":entry,"status":200,"depth":0},{"url":target,"depth":1}],
                        "links":[{"sourceUrl":entry,"targetUrl":target,"linkType":"follow"}],
                    },
                    "linkScores":{entry:0.00012345678901234567},
                },
            }))
            .unwrap();
        let mut raw = Vec::new();
        crate::reports::write_spooled_audit_raw(&report, &mut raw).unwrap();
        let legacy = Architecture::read(&raw[..]).unwrap().unwrap();
        let staged = Architecture::from_spooled(&report).unwrap().unwrap();
        let query = Query::parse(|key| (key == "focus").then_some(entry)).unwrap();
        let staged = staged.response(&query).unwrap().unwrap();
        assert_eq!(staged["edges"][0]["brokenLinkStatus"], 410);
        assert_eq!(staged, legacy.response(&query).unwrap().unwrap());
    }
}

#[cfg(test)]
mod entry_response_tests {
    use super::unauditable_reason;
    #[test]
    fn reference_empty_media_type_and_markup_refusals() {
        let u = "http://example.test/";
        for body in ["", " \t\n", "\u{feff}"] {
            assert!(
                unauditable_reason(u, Some("text/html"), body)
                    .unwrap()
                    .contains("empty response body")
            );
        }
        assert_eq!(
            unauditable_reason(u, Some(" Text/HTML; charset=utf-8"), "<p>ok"),
            None
        );
        assert_eq!(unauditable_reason(u, None, "<\u{feff}HTML>ok"), None);
        assert_eq!(unauditable_reason(u, None, "<htmlé>ok"), None);
        assert!(
            unauditable_reason(u, None, "<\u{85}HTML>ok")
                .unwrap()
                .contains("no HTML markup")
        );
        assert!(
            unauditable_reason(u, Some("application/json"), "{}")
                .unwrap()
                .contains("application/json, which is not an HTML page")
        );
        assert!(unauditable_reason(u, None, "plain text").is_some());
    }
}
