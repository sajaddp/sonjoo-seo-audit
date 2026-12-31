mod skill;
mod updates;
use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use sonjoo::{
    config, crawl_store, desktop, donation,
    engine::{self, AuditOptions},
    reports, server,
    storage::{self, Store},
};
use std::{
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};
#[derive(Parser)]
#[command(
    name = env!("CARGO_PKG_NAME"),
    version,
    about = "Sonjoo — free, open-source website auditing",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}
#[derive(Clone, Copy, Debug, ValueEnum)]
enum Format {
    Console,
    Json,
    #[value(name = "json.gz")]
    JsonGzip,
    Html,
    Markdown,
    Llm,
}

#[derive(Clone, Copy, ValueEnum)]
enum DesktopAction {
    /// Open the dashboard in the default browser.
    Open,
    /// Show whether the dashboard is running.
    Status,
    /// Stop the dashboard started by the launcher.
    Stop,
    #[value(hide = true)]
    Run,
}
impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Json => "json",
            Self::JsonGzip => "json.gz",
            Self::Html => "html",
            Self::Markdown => "markdown",
            Self::Llm => "llm",
        }
    }
}
#[derive(Args)]
struct AuditArgs {
    url: String,
    /// Look for a matching answer passage on the entry page using local text matching.
    #[arg(long)]
    question: Option<String>,
    #[arg(short = 'c', long, value_delimiter = ',')]
    categories: Vec<String>,
    #[arg(short = 'f', long, value_enum)]
    format: Option<Format>,
    #[arg(short = 'j', long)]
    json: bool,
    /// Write the report to this file.
    #[arg(short = 'o', long)]
    output: Option<PathBuf>,
    /// Write full JSON to a new --output file and print only a structured summary.
    #[arg(long, requires = "output", conflicts_with = "verbose")]
    summary: bool,
    #[arg(long)]
    crawl: bool,
    /// Audit only the URLs listed in the supplied XML sitemap or sitemap index.
    #[arg(long, conflicts_with_all=["crawl","discover_sitemaps","no_discover_sitemaps","max_depth"])]
    sitemap: bool,
    /// Discover additional crawl URLs from XML sitemaps.
    #[arg(long, requires = "crawl")]
    discover_sitemaps: bool,
    /// Disable sitemap-driven URL discovery.
    #[arg(long, requires = "crawl", conflicts_with = "discover_sitemaps")]
    no_discover_sitemaps: bool,
    #[arg(short='m',long,value_parser=clap::builder::RangedU64ValueParser::<usize>::new().range(1..))]
    max_pages: Option<usize>,
    /// Limit linked crawl scheduling depth (zero schedules only seeds).
    #[arg(long, requires="crawl", value_parser=clap::value_parser!(u16).range(0..=10000))]
    max_depth: Option<u16>,
    #[arg(long,value_parser=clap::value_parser!(u8).range(1..=20))]
    concurrency: Option<u8>,
    #[arg(long,value_parser=clap::value_parser!(u32).range(1000..=120000))]
    timeout: Option<u32>,
    #[arg(long)]
    cwv: bool,
    /// Render with Chromium and discover JavaScript links during crawls.
    #[arg(long)]
    render: bool,
    /// Audit HTTP responses without Chromium.
    #[arg(long, conflicts_with_all = ["render", "cwv", "mobile", "simulate_interaction"])]
    no_render: bool,
    #[arg(long)]
    mobile: bool,
    /// Mobile render attempts per crawl (default 25), or all eligible pages.
    #[arg(long, requires = "mobile", value_name = "N|all")]
    mobile_budget: Option<engine::MobileBudget>,
    #[arg(long)]
    simulate_interaction: bool,
    #[arg(long)]
    staging: bool,
    #[arg(short = 'r', long)]
    refresh: bool,
    #[arg(long)]
    no_save: bool,
    #[arg(long)]
    save: bool,
    /// Require a measured score at least this high (0 disables). Overrides ci.fail_under. Off by default.
    #[arg(long,value_parser=clap::value_parser!(u8).range(0..=100))]
    fail_under: Option<u8>,
    #[arg(short = 'v', long)]
    verbose: bool,
    #[arg(long,value_parser=clap::value_parser!(u8).range(0..=100))]
    min_coverage: Option<u8>,
    #[arg(long,value_parser=clap::value_parser!(u64).range(1..=86400))]
    max_duration: Option<u64>,
    #[arg(long)]
    ignore_crawl_delay: bool,
    #[arg(long)]
    config: Option<PathBuf>,
}
#[derive(Args)]
struct ReportArgs {
    query: Option<String>,
    #[arg(long)]
    list: bool,
    #[arg(long)]
    project: Option<String>,
    #[arg(long)]
    since: Option<String>,
    /// Read an exported JSON audit file.
    #[arg(long, conflicts_with_all = ["query", "list", "project", "since"])]
    input: Option<PathBuf>,
    #[arg(long, default_value = "table", value_parser = ["table", "json", "json.gz", "summary-v3-json", "evidence-json"])]
    format: String,
    #[arg(long)]
    rule_id: Option<String>,
    #[arg(long, requires = "rule_id")]
    url: Option<String>,
    #[arg(long, requires = "rule_id", value_parser = ["pass", "warn", "fail", "not-measured", "issues"])]
    status: Option<String>,
    #[arg(long, requires = "rule_id", value_parser = clap::value_parser!(u16).range(1..=200))]
    limit: Option<u16>,
}

impl ReportArgs {
    fn agent_view(&self) -> bool {
        matches!(self.format.as_str(), "summary-v3-json" | "evidence-json")
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Install or update the bundled sonjoo-audit agent skill offline.
    #[command(subcommand)]
    Skill(skill::Command),
    /// Import and manage independent local access logs.
    #[command(subcommand)]
    Logs(sonjoo::logs::Command),
    /// Fetch and store crawl pages without running audit rules
    Crawl {
        #[arg(required_unless_present = "resume", conflicts_with = "resume")]
        url: Option<String>,
        /// Resume a saved crawl using its existing URL and settings.
        #[arg(long, value_name = "CRAWL_ID")]
        resume: Option<String>,
        #[arg(short='m',long,value_parser=clap::builder::RangedU64ValueParser::<usize>::new().range(1..))]
        max_pages: Option<usize>,
        /// Limit crawl scheduling depth (zero schedules only seeds).
        #[arg(long, conflicts_with="resume", value_parser=clap::value_parser!(u16).range(0..=10000))]
        max_depth: Option<u16>,
        /// Discover additional crawl URLs from XML sitemaps.
        #[arg(long, conflicts_with = "resume")]
        discover_sitemaps: bool,
        /// Disable sitemap-driven URL discovery.
        #[arg(long, conflicts_with_all = ["resume", "discover_sitemaps"])]
        no_discover_sitemaps: bool,
        /// Render with Chromium to discover JavaScript links.
        #[arg(long, conflicts_with = "resume")]
        render: bool,
        /// Collect HTTP responses without Chromium.
        #[arg(long, conflicts_with_all = ["resume", "render", "mobile"])]
        no_render: bool,
        /// Also render mobile pages for parity checks.
        #[arg(long, conflicts_with = "resume")]
        mobile: bool,
        /// Mobile render attempts per crawl (default 25), or all eligible pages.
        #[arg(long, requires = "mobile", value_name = "N|all")]
        mobile_budget: Option<engine::MobileBudget>,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(short = 'v', long)]
        verbose: bool,
    },
    /// Evaluate stored crawl snapshots
    Analyze {
        crawl_id: Option<String>,
        #[arg(long)]
        latest: bool,
        #[arg(short = 'c', long, value_delimiter = ',')]
        categories: Vec<String>,
        #[arg(short = 'j', long)]
        json: bool,
        #[arg(long)]
        no_save: bool,
        #[arg(long)]
        save: bool,
        #[arg(short = 'v', long)]
        verbose: bool,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        staging: bool,
        /// Require a measured score at least this high (0 disables). Overrides ci.fail_under. Off by default.
        #[arg(long,value_parser=clap::value_parser!(u8).range(0..=100))]
        fail_under: Option<u8>,
    },
    /// Run an SEO audit on a URL
    Audit(AuditArgs),
    /// Export a saved audit's verified URLs as local sitemap XML in a new ZIP.
    Sitemap {
        /// Saved audit ID.
        id: String,
        #[arg(short, long)]
        output: PathBuf,
        /// Include only pages with verified image responses, with image tags.
        #[arg(long)]
        images: bool,
        /// Exclude matching page and image paths. Repeat for more patterns.
        #[arg(long)]
        exclude: Vec<String>,
    },
    /// Show how to make an optional donation to Sonjoo
    Donate,
    /// Open and manage the Sonjoo desktop dashboard
    Desktop {
        #[arg(value_enum, default_value = "open")]
        action: DesktopAction,
    },
    /// Run the loopback web dashboard
    Serve {
        #[arg(short = 'p', long, default_value_t = 7360)]
        port: u16,
        #[arg(long)]
        no_open: bool,
        #[arg(short = 'v', long)]
        verbose: bool,
        #[arg(long)]
        audit: Option<String>,
        #[arg(long)]
        crawl: bool,
        /// Discover additional crawl URLs from XML sitemaps.
        #[arg(long, requires_all = ["audit", "crawl"])]
        discover_sitemaps: bool,
        /// Disable sitemap-driven URL discovery.
        #[arg(long, requires_all = ["audit", "crawl"], conflicts_with = "discover_sitemaps")]
        no_discover_sitemaps: bool,
        /// Audit HTTP responses without Chromium.
        #[arg(long, requires = "audit", conflicts_with_all = ["cwv", "mobile", "simulate_interaction"])]
        no_render: bool,
        #[arg(short='m',long,value_parser=clap::builder::RangedU64ValueParser::<usize>::new().range(1..))]
        max_pages: Option<usize>,
        /// Limit linked crawl scheduling depth (zero schedules only seeds).
        #[arg(long, requires_all=["audit", "crawl"], value_parser=clap::value_parser!(u16).range(0..=10000))]
        max_depth: Option<u16>,
        #[arg(long)]
        cwv: bool,
        #[arg(short = 'c', long, value_delimiter = ',')]
        categories: Vec<String>,
        #[arg(long)]
        mobile: bool,
        /// Mobile render attempts per crawl (default 25), or all eligible pages.
        #[arg(long, requires = "mobile", value_name = "N|all")]
        mobile_budget: Option<engine::MobileBudget>,
        #[arg(long)]
        simulate_interaction: bool,
    },
    Init {
        #[arg(long)]
        name: Option<String>,
        #[arg(long,value_parser=["default","blog","ecommerce","ci"])]
        preset: Option<String>,
        #[arg(short = 'y', long)]
        yes: bool,
    },
    Config {
        key: Option<String>,
        value: Option<String>,
        #[arg(long)]
        global: bool,
        #[arg(long)]
        local: bool,
        #[arg(long)]
        list: bool,
        #[arg(long)]
        config: Option<PathBuf>,
        /// Print the effective configuration or its validation result as JSON.
        #[arg(long)]
        json: bool,
    },
    Mcp {
        #[arg(long)]
        allow_private: bool,
        #[arg(long)]
        allow_host: Vec<String>,
        /// Grant an MCP action for one exact origin (profile, delete or schedule).
        #[arg(long, value_name = "ACTION=ORIGIN")]
        allow_write: Vec<String>,
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// View saved or exported audit reports.
    Report(ReportArgs),
    /// Compare saved audits of a domain
    Compare {
        domain: Option<String>,
        #[arg(long)]
        against: Option<String>,
        #[arg(long)]
        trend: bool,
        #[arg(short = 'j', long)]
        json: bool,
        #[arg(long)]
        fail_on_regression: bool,
    },
    /// Describe an audit rule and its weight
    Explain {
        rule_id: Option<String>,
        #[arg(long,num_args=0..=1,default_missing_value="*")]
        list: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Check the local installation and release status.
    #[command(name = "self")]
    SelfCommand {
        #[command(subcommand)]
        command: SelfCommands,
    },
    /// Database statistics
    Db {
        #[command(subcommand)]
        command: DbCommands,
    },
}
#[derive(Subcommand)]
enum SelfCommands {
    /// Check local components and agent skill compatibility without installing or updating anything.
    Doctor {
        #[arg(short = 'v', long)]
        verbose: bool,
    },
    /// Update a portable CLI or show how to update a managed installation.
    Update {
        /// Only check for a release. Do not change the installation.
        #[arg(long)]
        check: bool,
        #[arg(long)]
        json: bool,
    },
}
#[derive(Subcommand)]
enum DbCommands {
    Stats {
        #[arg(short = 'v', long)]
        verbose: bool,
    },
}
#[derive(Debug)]
struct Failure {
    code: &'static str,
    message: String,
    hint: Option<String>,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(f)
    }
}
impl std::error::Error for Failure {}
fn failure(code: &'static str, message: impl Into<String>, hint: Option<String>) -> anyhow::Error {
    Failure {
        code,
        message: message.into(),
        hint,
    }
    .into()
}
fn categories(cats: Vec<String>) -> Result<Vec<String>> {
    for c in &cats {
        if !engine::categories().iter().any(|v| v["id"] == *c) {
            return Err(failure(
                "usage",
                format!(
                    "Invalid category: \"{c}\". Valid: {}",
                    engine::categories()
                        .iter()
                        .filter_map(|c| c["id"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None,
            ));
        }
    }
    Ok(cats)
}
fn loaded(
    path: Option<&Path>,
    cli: &Value,
    cats: &[String],
    fail_under: Option<u8>,
) -> Result<config::LoadedConfig> {
    let mut loaded = config::load_cli_config(&std::env::current_dir()?, cli, path)
        .map_err(|e| failure("config", e.to_string(), None))?;
    for warning in
        config::assert_runnable_config(&loaded.config, loaded.config_path.as_deref(), cats)
            .map_err(|e| failure("config", e.to_string(), None))?
    {
        eprintln!("Config warning: {warning}");
    }
    if let Some(threshold) = fail_under {
        loaded.config["ci"]["fail_under"] = json!(threshold);
    }
    Ok(loaded)
}
fn sitemap_override(enable: bool, disable: bool) -> Option<bool> {
    (enable || disable).then_some(enable)
}

fn resolve_browser_render(
    cwv: bool,
    render: bool,
    mobile: bool,
    simulate: bool,
) -> (bool, bool, bool) {
    let measure = cwv || render || mobile || simulate;
    (measure, measure && mobile, measure && simulate)
}
fn resolve_output_target(
    format: Option<Format>,
    json_flag: bool,
    output: Option<PathBuf>,
    config: &Value,
) -> (String, Option<PathBuf>) {
    let configured = config["format"].as_str().unwrap_or("console");
    let resolved = format
        .map(Format::name)
        .unwrap_or_else(|| {
            if json_flag {
                "json"
            } else if configured == "text" {
                "console"
            } else {
                configured
            }
        })
        .to_owned();
    let output = output.or_else(|| {
        if format.is_some() || json_flag {
            None
        } else {
            config["path"]
                .as_str()
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
        }
    });
    (resolved, output)
}
fn write_json_stdout(write_json: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    // Match println!'s treatment of stdout write failures, including a closed pipe.
    if let Err(error) = write_json(&mut stdout) {
        if let Some(io_error) = error
            .downcast_ref::<serde_json::Error>()
            .filter(|error| error.is_io())
        {
            panic!("failed printing to stdout: {io_error}");
        }
        return Err(error);
    }
    writeln!(stdout)
        .and_then(|()| stdout.flush())
        .unwrap_or_else(|error| panic!("failed printing to stdout: {error}"));
    Ok(())
}
fn persist_audit(
    header: &Value,
    config: &Value,
    no_save: bool,
    explicit_save: bool,
    console: bool,
    save: impl FnOnce(Store, &str) -> Result<String>,
) -> Result<()> {
    if no_save || (!explicit_save && config["output"]["save"] == false) {
        return Ok(());
    }
    let project = config["project"]["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let id = Store::open()
        .and_then(|store| save(store, project))
        .map_err(|error| {
            anyhow::anyhow!(
                "save-failed: Could not store the audit in {}: {error:#}",
                storage::home().join("audits.db").display()
            )
        })?;
    if console {
        let domain = url::Url::parse(header["url"].as_str().unwrap_or(""))
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        println!("  Saved as {id} — compare with: sonjoo compare {domain}");
    }
    Ok(())
}

fn write_audit_json_output(
    output: Option<&Path>,
    new_file: bool,
    gzip: bool,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    if gzip {
        return write_gzip_audit_output(output, new_file, write);
    }
    if let Some(path) = output {
        publish_report(path, new_file, |file| {
            let mut buffered = io::BufWriter::new(file);
            write(&mut buffered)?;
            buffered.flush()?;
            Ok(())
        })
    } else {
        write_json_stdout(write)
    }
}

fn publish_report(
    path: &Path,
    new_file: bool,
    serialize: impl FnOnce(&mut std::fs::File) -> Result<()>,
) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    serialize(file.as_file_mut())?;
    file.as_file().sync_all()?;
    if new_file {
        file.persist_noclobber(path).map_err(|error| error.error)?;
    } else {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if !metadata.is_file() => {
                anyhow::bail!("Refusing to replace a symlink or special file")
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        file.persist(path).map_err(|error| error.error)?;
    }
    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    eprintln!("Report saved to: {}", path.display());
    Ok(())
}

fn write_gzip_audit_output(
    output: Option<&Path>,
    new_file: bool,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    if let Some(path) = output {
        publish_report(path, new_file, |file| reports::write_gzip_json(file, write))?;
    } else {
        reports::write_gzip_json(io::stdout().lock(), |writer| {
            write(&mut *writer)?;
            writeln!(writer)?;
            Ok(())
        })?;
    }
    Ok(())
}

fn text(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v.to_string())
}
fn cli_progress(state: &Value, format: &str, verbose: bool, crawl: bool) {
    let console = format == "console";
    if !console && !verbose {
        return;
    }
    let log = |line: &str| {
        if console {
            println!("{line}")
        } else {
            eprintln!("{line}")
        }
    };
    match state["event"].as_str() {
        Some("category-start") => {
            if verbose && !console {
                eprintln!("Auditing {}...", text(&state["categoryName"]));
            } else if !crawl {
                eprintln!("- Auditing {}...", text(&state["categoryName"]));
            }
        }
        Some("rule-complete") => {
            if verbose && !console {
                let icon = match state["result"]["status"].as_str() {
                    Some("pass") => "✓",
                    Some("warn") => "⚠",
                    Some("fail") => "✗",
                    _ => "–",
                };
                eprintln!("  {icon} {}", text(&state["ruleName"]));
            }
        }
        Some("category-complete") => {
            if crawl {
                return;
            }
            let r = &state["result"];
            if r["score"].is_null() {
                let score_state = match r["scoreState"].as_str() {
                    Some("not-applicable") => "Not applicable",
                    Some("unavailable") => "Unavailable",
                    _ => "Evidence only",
                };
                log(&format!(
                    "  – {} · {score_state} · {} advisory observations, {} not measured",
                    text(&state["categoryName"]),
                    r["advisoryCount"].as_u64().unwrap_or_default(),
                    r["notMeasuredCount"].as_u64().unwrap_or_default()
                ));
                return;
            }
            let (p, w, f, n) = (
                r["passCount"].as_u64().unwrap_or(0),
                r["warnCount"].as_u64().unwrap_or(0),
                r["failCount"].as_u64().unwrap_or(0),
                r["notMeasuredCount"].as_u64().unwrap_or(0),
            );
            let mut counts = format!("{p} passed");
            for (count, label) in [(w, "warnings"), (f, "failed"), (n, "not measured")] {
                if count > 0 {
                    counts += &format!(", {count} {label}");
                }
            }
            log(&format!(
                "  {} {:20} {:>3} {counts}",
                if f > 0 {
                    "✗"
                } else if w > 0 {
                    "⚠"
                } else {
                    "✓"
                },
                text(&state["categoryName"]),
                r["score"]
            ));
        }
        _ => {
            if verbose && state["pages"]["completed"].as_u64().is_some_and(|n| n > 0) {
                eprintln!(
                    "  [{}/{}] {}",
                    state["pages"]["completed"],
                    state["pages"]["total"],
                    text(&state["pages"]["currentUrl"])
                );
            }
        }
    }
}
fn run(command: Commands, cancel: Arc<AtomicBool>) -> Result<u8> {
    match command {
        Commands::Logs(action) => sonjoo::logs::command(action, &cancel),
        Commands::Sitemap {
            id,
            output,
            images,
            exclude,
        } => {
            let mut file = tempfile::NamedTempFile::new_in(
                output
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new(".")),
            )?;
            let summary =
                Store::open()?.write_sitemaps(&id, images, exclude, file.as_file_mut())?;
            file.persist_noclobber(&output)?;
            println!("{summary}");
            Ok(0)
        }
        Commands::Audit(a) => {
            if a.min_coverage.is_some() && !a.crawl && !a.sitemap {
                bail!("--min-coverage requires --crawl or --sitemap")
            }
            let cats = categories(a.categories)?;
            let mut overrides = json!({});
            for (k, v) in [
                ("max_pages", a.max_pages.map(|v| json!(v))),
                ("max_depth", a.max_depth.map(|v| json!(v))),
                ("concurrency", a.concurrency.map(|v| json!(v))),
                ("timeout_ms", a.timeout.map(|v| json!(v))),
            ] {
                if let Some(v) = v {
                    overrides["crawler"][k] = v;
                }
            }
            let loaded = loaded(a.config.as_deref(), &overrides, &cats, a.fail_under)?;
            let config_path = loaded.config_path;
            let mut config = loaded.config;
            let mut opts = AuditOptions::from_config(a.url, &config)?;
            opts.question = a.question.map(|q| q.trim().to_owned());
            opts.crawl = a.crawl || a.sitemap;
            opts.sitemap_only = a.sitemap;
            opts.discover_sitemaps = sitemap_override(a.discover_sitemaps, a.no_discover_sitemaps);
            opts.categories = cats;
            let (measure, mobile, simulate) = resolve_browser_render(
                a.cwv,
                a.render || (!a.no_render && opts.measure_cwv),
                a.mobile,
                a.simulate_interaction,
            );
            opts.measure_cwv = measure;
            opts.mobile = mobile;
            opts.mobile_budget = a.mobile_budget.unwrap_or_default();
            opts.simulate_interaction = simulate;
            opts.save = !a.no_save && (a.save || opts.save);
            opts.staging = a.staging;
            opts.refresh = a.refresh;
            opts.ignore_crawl_delay = a.ignore_crawl_delay;
            opts.max_duration = a.max_duration.or_else(|| {
                config["crawler"]["max_duration_s"]
                    .as_u64()
                    .filter(|n| *n > 0)
            });
            if a.summary
                && a.format
                    .is_some_and(|format| !matches!(format, Format::Json | Format::JsonGzip))
            {
                return Err(failure("usage", "--summary requires JSON output", None));
            }
            let (format, output) =
                resolve_output_target(a.format, a.json || a.summary, a.output, &config["output"]);
            let format = format.as_str();
            let gzip = format == "json.gz";
            let show_update = updates::background(
                format == "console" && !a.json && !a.summary && output.is_none(),
            );
            // Console crawls report page progress. Structured output shows rule events in verbose mode.
            config["_runtime"]["cliProgress"] = json!(if format == "console" {
                !opts.crawl
            } else {
                a.verbose
            });
            // The CLI uses the page counters and explicit rule/category events.
            config["_runtime"]["compactPageProgress"] = json!(true);
            if format == "console" {
                println!(
                    "\n {}\n\n  v{}  •  {}\n{}",
                    sonjoo::PRODUCT_NAME,
                    env!("CARGO_PKG_VERSION"),
                    env!("CARGO_PKG_REPOSITORY"),
                    "─".repeat(50)
                );
                println!(
                    "Config: {}",
                    config_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(none, using defaults)".into())
                );
                println!(
                    "Auditing: {}",
                    url::Url::parse(&opts.url)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                        .unwrap_or_else(|| opts.url.clone())
                );
                if opts.crawl {
                    println!("Max pages: {}", config["crawler"]["max_pages"]);
                }
                println!("\n");
            } else if a.verbose {
                eprintln!();
            }
            if opts.crawl && (format == "console" || a.verbose) {
                let message = format!(
                    "\nCrawling and auditing up to {} pages...\n(Each page runs {} SEO checks across 20 categories)\n",
                    opts.max_pages,
                    engine::rule_count()
                );
                if format == "console" {
                    println!("{message}")
                } else {
                    eprintln!("{message}")
                }
            }
            let started = std::time::Instant::now();
            let database = storage::home().join("audits.db");
            let mut report = engine::audit_for_store(
                &opts,
                &config,
                cancel.clone(),
                |state| {
                    if state["resumed"] == true {
                        eprintln!(
                            "Resuming interrupted audit {}. Use --refresh for a fresh capture.",
                            text(&state["checkpointId"])
                        );
                    }
                    cli_progress(&state, format, a.verbose, opts.crawl)
                },
                opts.save.then_some((database.as_path(), "cli")),
            )?;
            report.apply_gate(&config, None, a.min_coverage.map(f64::from));
            let gate = &report.header["gate"];
            let code = gate["exitCode"].as_u64().unwrap_or(0) as u8;
            let header = &report.header;
            if format == "console" {
                println!(
                    "\n✓ Audited {} {} in {:.1}s",
                    header["crawledPages"],
                    if header["crawledPages"] == 1 {
                        "page"
                    } else {
                        "pages"
                    },
                    started.elapsed().as_secs_f64()
                );
            }
            persist_audit(
                header,
                &config,
                a.no_save,
                a.save,
                format == "console",
                |store, project| {
                    store.save_spooled_with(&report, "cli", Some(project), Some(&config))
                },
            )?;
            let writes_to_file = output.is_some();
            let completed = header["completionState"]
                .as_str()
                .is_none_or(|state| state == "completed");
            let gate_reason = header["gate"]["reason"].as_str().map(str::to_owned);
            write_audit_json_output(output.as_deref(), a.summary, gzip, |writer| {
                if gzip || format == "json" {
                    reports::write_spooled_audit(&report, writer)
                } else {
                    reports::write_spooled_presentation(&report, format, writer)
                }
            })?;
            if a.summary {
                let summary = reports::agent::summarize(header, Some(&report.report_summary));
                write_json_stdout(|writer| Ok(serde_json::to_writer(writer, &summary)?))?;
            }
            if format == "console"
                && !writes_to_file
                && code == 0
                && completed
                && io::stdout().is_terminal()
            {
                println!(
                    "\nIf Sonjoo saved you time, would you be open to giving ${} toward the next improvement?\nEven $1 matters. Run sonjoo donate for the transfer details.",
                    donation::SUGGESTED_USDT
                );
            }
            if let Some(reason) = gate_reason.filter(|_| !a.summary) {
                eprintln!("Exit 1: {reason}");
            }
            show_update();
            Ok(code)
        }
        Commands::Donate => {
            println!(
                "Support Sonjoo\n\nDonations are optional. Consider giving the equivalent of ${}. Even $1 matters.",
                donation::SUGGESTED_USDT
            );
            for network in donation::NETWORKS {
                println!(
                    "\n{} Mainnet · {}\nRecipient wallet\n{}\nNetwork fee in {}",
                    network.name, network.assets, network.recipient, network.fee
                );
                if let Some(id) = network.chain_id {
                    println!("Chain ID {id}");
                }
            }
            println!(
                "\nCheck the network and recipient before sending. Never send funds to a token mint or contract."
            );
            Ok(0)
        }
        Commands::Crawl {
            url,
            resume,
            max_pages,
            max_depth,
            discover_sitemaps,
            no_discover_sitemaps,
            render,
            no_render,
            mobile,
            mobile_budget,
            output,
            verbose,
        } => {
            let output = output.as_deref();
            let (journal, opts, config) = if let Some(id) = resume {
                let journal = crawl_store::CrawlJournal::resume(output, &id)?;
                let (mut opts, mut config) = journal.profile()?;
                if let Some(max_pages) = max_pages {
                    if max_pages < opts.max_pages {
                        bail!(
                            "The resumed crawl's page limit must be at least {}",
                            opts.max_pages
                        );
                    }
                    opts.max_pages = max_pages;
                    config["crawler"]["max_pages"] = json!(max_pages);
                    journal.update_profile(&opts, &config)?;
                }
                (journal, opts, config)
            } else {
                let mut overrides = json!({});
                if let Some(max_pages) = max_pages {
                    overrides["crawler"]["max_pages"] = json!(max_pages);
                }
                if let Some(max_depth) = max_depth {
                    overrides["crawler"]["max_depth"] = json!(max_depth);
                }
                let config = loaded(None, &overrides, &[], None)?.config;
                let url = sonjoo::context::validate_url(&url.expect("URL required by CLI"))?;
                let mut opts = AuditOptions::from_config(url.into(), &config)?;
                opts.crawl = true;
                opts.discover_sitemaps = sitemap_override(discover_sitemaps, no_discover_sitemaps);
                opts.measure_cwv = mobile || render || (!no_render && opts.measure_cwv);
                opts.mobile = mobile;
                opts.mobile_budget = mobile_budget.unwrap_or_default();
                opts.validate()?;
                let journal = crawl_store::CrawlJournal::create(output, &opts, &config)?;
                (journal, opts, config)
            };
            let show_update = updates::background(output.is_none());
            let id = journal.id();
            println!(
                "Starting crawl...\n  URL: {}\n  Max pages: {}\n  Crawl ID: {id}\n  Resume with: sonjoo crawl --resume {id}",
                opts.url, opts.max_pages
            );
            if let Some(directory) = output {
                println!("  Use the same --output directory: {}", directory.display());
            }
            let started = std::time::Instant::now();
            let progress = |state| {
                if verbose {
                    eprintln!("{state}")
                }
            };
            let (page_count, failures, reason, coverage) = {
                let run =
                    engine::collect_journal_snapshot(&opts, &config, cancel, &journal, progress)?;
                let counts = (
                    run.page_count(),
                    run.collected.failures,
                    run.collected.crawl_report["diagnostics"]["stopReason"].clone(),
                    reports::discovery_coverage_lines(&run.collected.crawl_report["discovery"])
                        .collect::<Vec<_>>(),
                );
                crawl_store::save_streamed_journal_snapshot(&journal, &opts, run, &config, output)?;
                counts
            };
            println!(
                "\nCrawl complete!\n  Pages crawled: {page_count}\n  Errors: {failures}\n  Duration: {:.1}s\n  Crawl ID: {id}",
                started.elapsed().as_secs_f64()
            );
            if let Some(reason) = reason.as_str() {
                println!("  Stop reason: {reason}");
            }
            for line in coverage {
                println!("  {line}");
            }
            println!("\nRun analysis with:\n  sonjoo analyze {id}");
            if let Some(directory) = output {
                println!("  Run from the output directory: {}", directory.display());
            }
            show_update();
            Ok(0)
        }
        Commands::Analyze {
            crawl_id,
            latest,
            categories: cats,
            json,
            no_save,
            save,
            verbose,
            staging,
            config: config_path,
            fail_under,
        } => {
            let cats = categories(cats)?;
            let mut config = loaded(config_path.as_deref(), &json!({}), &cats, fail_under)?.config;
            config["_runtime"]["storedAnalysis"] = json!(true);
            let requested = if latest { None } else { crawl_id.as_deref() };
            let (mut opts, collected) = crawl_store::load_spooled_with_config(requested, &config)
            .map_err(|error| {
                if error.to_string().contains("resource-exhausted:") {
                    return error;
                }
                failure(
                    if latest || crawl_id.is_none() {
                        "no-crawls"
                    } else {
                        "crawl-not-found"
                    },
                    if latest || crawl_id.is_none() {
                        "No crawls found.".into()
                    } else {
                        format!("Crawl not found: {}", crawl_id.as_deref().unwrap())
                    },
                    Some(if latest || crawl_id.is_none() {
                        "Run `sonjoo crawl <url>` first.".into()
                    } else {
                        "Run `sonjoo analyze --latest` to analyze the newest crawl, or check .sonjoo/crawls/ for saved crawl IDs.".into()
                    }),
                )
            })?;
            if collected.page_count() == 0 {
                return Err(failure(
                    "empty-crawl",
                    "No pages in crawl data.",
                    Some("Re-run the crawl: sonjoo crawl <url>".into()),
                ));
            }
            eprintln!(
                "Analyzing crawl...\n  Crawl ID: {}\n  URL: {}\n  Pages: {}\n",
                collected.id(),
                opts.url,
                collected.page_count()
            );
            let show_update = updates::background(!json);
            opts.measure_cwv &= opts.mobile;
            opts.simulate_interaction = false;
            opts.categories = cats;
            opts.staging = staging;
            opts.timeout = config["crawler"]["timeout_ms"]
                .as_f64()
                .unwrap_or(opts.timeout as f64) as u64;
            let mut report = collected.analyze(&opts, &config, cancel, |state| {
                if verbose {
                    eprintln!("{state}")
                }
            })?;
            // The crawl's stored scope is authoritative even when analysis uses a new config.
            if let Some(crawler) = config["crawler"].as_object_mut() {
                crawler.remove("max_depth");
            }
            if let Some(depth) = report.header["run"].get("maxDepth") {
                config["crawler"]["max_depth"] = depth.clone();
            }
            report.apply_gate(&config, None, None);
            let gate = &report.header["gate"];
            let code = gate["exitCode"].as_u64().unwrap_or(0) as u8;
            let gate_reason = gate["reason"].as_str().map(str::to_owned);
            persist_audit(
                &report.header,
                &config,
                no_save,
                save,
                false,
                |store, project| {
                    store.save_spooled_with(&report, "cli", Some(project), Some(&config))
                },
            )?;
            if let Some(o) = report.header.as_object_mut() {
                o.remove("completionState");
            }
            if let Some(e) = report.header["extras"].as_object_mut() {
                for k in ["linkScores", "linkScoreSummary", "completion"] {
                    e.remove(k);
                }
                if e.is_empty() {
                    report.header.as_object_mut().unwrap().remove("extras");
                }
            }
            if json {
                reports::omit_analysis_run(&mut report.header);
                write_json_stdout(|writer| reports::write_spooled_audit(&report, writer))?;
            } else {
                reports::write_spooled_crawl_console(&report, &mut io::stdout().lock())?;
                println!();
            }
            if let Some(reason) = gate_reason {
                eprintln!("Exit 1: {reason}");
            }
            show_update();
            Ok(code)
        }
        Commands::Desktop { action } => {
            match action {
                DesktopAction::Open => desktop::open()?,
                DesktopAction::Status => desktop::status()?,
                DesktopAction::Stop => desktop::stop()?,
                DesktopAction::Run => {
                    tokio::runtime::Runtime::new()?.block_on(server::serve_desktop())?
                }
            }
            Ok(0)
        }
        Commands::Serve {
            port,
            no_open,
            verbose,
            audit,
            crawl,
            discover_sitemaps,
            no_discover_sitemaps,
            no_render,
            max_pages,
            max_depth,
            cwv,
            categories: cats,
            mobile,
            mobile_budget,
            simulate_interaction,
        } => {
            let cats = categories(cats)?;
            if audit.is_none()
                && (crawl
                    || max_pages.is_some()
                    || cwv
                    || !cats.is_empty()
                    || mobile
                    || simulate_interaction)
            {
                bail!("Audit options require --audit <url>")
            }
            let initial = audit.map(|url| {
                let (measure_cwv, mobile, simulate_interaction) = resolve_browser_render(
                    cwv,
                    !no_render && AuditOptions::default().measure_cwv,
                    mobile,
                    simulate_interaction,
                );
                AuditOptions {
                    url,
                    crawl,
                    discover_sitemaps: sitemap_override(discover_sitemaps, no_discover_sitemaps),
                    max_pages: max_pages.unwrap_or(config::DEFAULT_AUDIT_MAX_PAGES),
                    measure_cwv,
                    categories: cats,
                    mobile,
                    mobile_budget: mobile_budget.unwrap_or_default(),
                    simulate_interaction,
                    ..Default::default()
                }
            });
            tokio::runtime::Runtime::new()?.block_on(server::serve_with_initial_depth(
                port,
                no_open,
                verbose,
                initial,
                max_depth.map(usize::from),
            ))?;
            Ok(0)
        }
        Commands::Init { name, preset, yes } => {
            let cwd = std::env::current_dir()?;
            let path = cwd.join(config::CONFIG_FILE);
            if path.exists() {
                println!("{} already exists in this directory.", config::CONFIG_FILE);
                if prompt("Overwrite?", "n")?.to_lowercase() != "y" {
                    println!("Aborted.");
                    return Ok(0);
                }
            }
            let default = cwd
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("my-project");
            let (name, preset) = if yes {
                (
                    name.filter(|s| !s.is_empty())
                        .unwrap_or_else(|| default.into()),
                    preset.unwrap_or_else(|| "default".into()),
                )
            } else {
                let name = prompt("Project name", default)?;
                println!(
                    "\nSelect a preset:\n  1. default - Standard configuration\n  2. blog - Optimized for blog/content sites\n  3. ecommerce - Optimized for e-commerce sites\n  4. ci - Minimal config for CI/CD pipelines"
                );
                let preset = match prompt("Enter choice", "1")?.as_str() {
                    "2" => "blog",
                    "3" => "ecommerce",
                    "4" => "ci",
                    _ => "default",
                }
                .into();
                (name, preset)
            };
            let mut config = config::preset_config(&preset)?;
            config["project"] = json!({"name":name,"domains":[]});
            config::write_config_file(&path, &config)?;
            println!(
                "\nCreated {file}\n\nNext steps:\n  1. Edit {file} to customize settings\n  2. Run: sonjoo audit <url>\n",
                file = config::CONFIG_FILE
            );
            Ok(0)
        }
        Commands::Config {
            key,
            value,
            global,
            local: _,
            list,
            config: explicit,
            json,
        } => config_command(key, value, global, list, explicit, json),
        Commands::Mcp {
            allow_private,
            allow_host,
            allow_write,
            config,
        } => {
            sonjoo::mcp::serve(sonjoo::mcp::Options {
                allow_private,
                allow_hosts: allow_host,
                allow_write,
                config,
            })?;
            Ok(0)
        }
        Commands::Skill(command) => command.run(),
        Commands::Report(args) => report_command(args),
        Commands::Compare {
            domain,
            against,
            trend,
            json,
            fail_on_regression,
        } => compare_command(domain, against, trend, json, fail_on_regression),
        Commands::Explain {
            rule_id,
            list,
            json,
        } => {
            if let Some(filter) = list {
                if filter != "*" && !engine::categories().iter().any(|c| c["id"] == filter) {
                    return Err(failure(
                        "usage",
                        format!("Unknown category \"{filter}\"."),
                        Some(format!(
                            "Valid: {}",
                            engine::categories()
                                .iter()
                                .filter_map(|c| c["id"].as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                    ));
                }
                let rules = storage::list_rule_ids((filter != "*").then_some(filter.as_str()));
                if json {
                    println!("{}", serde_json::to_string_pretty(&rules)?)
                } else {
                    for r in rules {
                        println!("{}  {}", text(&r["id"]), text(&r["name"]));
                    }
                }
            } else {
                let id = rule_id
                    .ok_or_else(|| failure("usage", "Name a rule id, or pass --list.", None))?;
                let explanation = storage::explain_rule(&id)
                    .map_err(|e| failure("unknown-rule", e.to_string(), None))?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&explanation)?)
                } else {
                    println!("{}", storage::format_explanation(&explanation));
                }
            }
            Ok(0)
        }
        Commands::SelfCommand {
            command: SelfCommands::Doctor { verbose },
        } => doctor(verbose),
        Commands::SelfCommand {
            command: SelfCommands::Update { check, json },
        } => Ok(updates::update(check, json)),
        Commands::Db { command } => db_command(command),
    }
}
fn prompt(question: &str, default: &str) -> Result<String> {
    print!("{question} ({default}): ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(if line.trim().is_empty() {
        default.into()
    } else {
        line.trim().into()
    })
}
fn prepare_home(home: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(home)
}

fn config_command(
    key: Option<String>,
    value: Option<String>,
    global: bool,
    list: bool,
    path: Option<PathBuf>,
    json_mode: bool,
) -> Result<u8> {
    let cwd = std::env::current_dir()?;
    if key.as_deref() == Some("validate") {
        let mut load_error = false;
        let v = match config::load_cli_config(&cwd, &json!({}), path.as_deref()) {
            Ok(c) => {
                let validation = config::validate_config(&c.config, false);
                json!({"valid":validation.valid,"configPath":c.config_path,"errors":validation.errors,"warnings":validation.warnings})
            }
            Err(e) => {
                load_error = true;
                json!({"valid":false,"configPath":path,"errors":[{"path":"","message":e.to_string()}],"warnings":[]})
            }
        };
        let valid = v["valid"] == true;
        if json_mode {
            println!("{}", serde_json::to_string_pretty(&v)?)
        } else if load_error {
            eprintln!("✗ {}", text(&v["errors"][0]["message"]));
        } else {
            eprintln!(
                "Validating configuration...\nConfig file: {}\n",
                v["configPath"].as_str().unwrap_or("(using defaults)")
            );
            for (key, glyph) in [("errors", "✗"), ("warnings", "⚠")] {
                for issue in v[key].as_array().into_iter().flatten() {
                    eprintln!(
                        "{glyph} {}: {}",
                        text(&issue["path"]),
                        text(&issue["message"])
                    );
                    if let Some(v) = issue.get("value") {
                        eprintln!("  Value: {v}");
                    }
                }
            }
            if valid {
                println!(
                    "✓ {}",
                    if v["warnings"].as_array().is_some_and(|a| !a.is_empty()) {
                        "Configuration is valid (with warnings)"
                    } else {
                        "Configuration is valid."
                    }
                );
            } else {
                let n = v["errors"].as_array().map(Vec::len).unwrap_or(0);
                eprintln!(
                    "\n✗ Configuration has {n} {}",
                    if n == 1 { "error" } else { "errors" }
                );
            }
        }
        return Ok(if valid { 0 } else { 2 });
    }
    if key.as_deref() == Some("path") {
        println!("Configuration Paths\n{}\n", "=".repeat(50));
        for (label, path) in [
            ("Global directory", storage::home()),
            ("Global settings", config::global_settings_path()),
        ] {
            println!(
                "{label}:\n  {}\n  ({})\n",
                path.display(),
                if path.exists() {
                    "exists"
                } else {
                    "does not exist"
                }
            );
        }
        println!("TOML config file:");
        if let Some(path) = config::find_config_file(&cwd) {
            println!("  {}\n  (exists)", path.display());
        } else {
            println!("  (not found in directory tree)");
        }
        let path = config::project_settings_path(&cwd);
        println!(
            "\nLocal settings:\n  {}\n  ({})",
            path.display(),
            if path.exists() {
                "exists"
            } else {
                "does not exist"
            }
        );
        return Ok(0);
    }
    let mut effective = config::load_cli_config(&cwd, &json!({}), path.as_deref())?;
    effective.config["updates"] = json!({"enabled": updates::enabled(&storage::home())});
    if json_mode && (list || key.is_none() || key.as_deref() == Some("show")) {
        println!("{}", serde_json::to_string_pretty(&effective.config)?);
        return Ok(0);
    }
    if key.as_deref() == Some("show") {
        println!(
            "Merged Configuration\n{}\n\nSources (in priority order):\n  1. Built-in defaults",
            "=".repeat(50)
        );
        let global = config::global_settings_path();
        println!(
            "  2. Global settings: {}",
            if global.exists() {
                global.display().to_string()
            } else {
                "(not found)".into()
            }
        );
        println!(
            "  3. TOML config: {}",
            effective
                .config_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(not found)".into())
        );
        let local = config::project_settings_path(&cwd);
        println!(
            "  4. Local settings: {}\n\nConfiguration:\n\n{}",
            if local.exists() {
                local.display().to_string()
            } else {
                "(not found)".into()
            },
            serde_json::to_string_pretty(&effective.config)?
        );
        return Ok(0);
    }
    if list || key.is_none() {
        println!(
            "Current configuration:\n\nConfig file: {}\n\n{}",
            effective
                .config_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(using defaults)".into()),
            serde_json::to_string_pretty(&effective.config)?
        );
        return Ok(0);
    }
    let key = key.unwrap();
    if let Some(raw) = value.filter(|s| !s.is_empty()) {
        if key == "updates.enabled" && (!global || !matches!(raw.as_str(), "true" | "false")) {
            bail!("Use sonjoo config updates.enabled true|false --global")
        }
        let path = if global {
            prepare_home(&storage::home())?;
            config::global_settings_path()
        } else {
            config::project_settings_path(&cwd)
        };
        let mut settings = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or_else(|| json!({}));
        let value = serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw));
        config::set_value(&mut settings, &key, value.clone())?;
        config::write_settings_file(&path, &settings)?;
        println!(
            "Set {key} = {value} ({})",
            if global { "global" } else { "local" }
        );
    } else if let Some(value) = config::get_value(&effective.config, &key) {
        println!("{}", serde_json::to_string_pretty(value)?)
    } else {
        eprintln!("Key not found: {key}");
        return Ok(1);
    }
    Ok(0)
}
fn table(headers: &[&str], widths: &[usize], rows: &[Vec<String>]) -> String {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    fn border(widths: &[usize], left: char, middle: char, right: char) -> String {
        format!(
            "{left}{}{right}",
            widths
                .iter()
                .map(|w| "─".repeat(*w))
                .collect::<Vec<_>>()
                .join(&middle.to_string())
        )
    }
    fn line(cells: &[String], widths: &[usize]) -> String {
        let cells = cells
            .iter()
            .zip(widths)
            .map(|(value, width)| {
                let capacity = width.saturating_sub(2);
                let mut value = value.clone();
                if value.width() > capacity {
                    let mut kept = String::new();
                    let mut used = 0;
                    for c in value.chars() {
                        let n = c.width().unwrap_or(0);
                        if used + n > capacity.saturating_sub(1) {
                            break;
                        }
                        kept.push(c);
                        used += n;
                    }
                    value = kept + "…";
                }
                format!(
                    " {value}{} ",
                    " ".repeat(capacity.saturating_sub(value.width()))
                )
            })
            .collect::<Vec<_>>()
            .join("│");
        format!("│{cells}│")
    }
    let mut out = vec![
        border(widths, '┌', '┬', '┐'),
        line(
            &headers.iter().map(|s| (*s).into()).collect::<Vec<_>>(),
            widths,
        ),
    ];
    for row in rows {
        out.push(border(widths, '├', '┼', '┤'));
        let height = row
            .iter()
            .map(|s| s.lines().count())
            .max()
            .unwrap_or(1)
            .max(1);
        for i in 0..height {
            out.push(line(
                &row.iter()
                    .map(|s| s.lines().nth(i).unwrap_or("").into())
                    .collect::<Vec<_>>(),
                widths,
            ));
        }
    }
    out.push(border(widths, '└', '┴', '┘'));
    out.join("\n")
}
fn local_date(raw: &str, short: bool) -> String {
    engine::timestamp_millis(raw)
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
        .map(|date| {
            date.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime(if short {
                    "%Y-%m-%d %H:%M"
                } else {
                    "%-m/%-d/%Y, %-I:%M:%S %p"
                })
                .to_string()
        })
        .unwrap_or_else(|| "Invalid Date".into())
}
fn delta(v: i64) -> String {
    if v > 0 {
        format!("+{v}")
    } else {
        v.to_string()
    }
}
fn trend_glyph(v: i64) -> &'static str {
    if v > 0 {
        "▲"
    } else if v < 0 {
        "▼"
    } else {
        "="
    }
}
fn comparison_table(result: &Value) {
    let c = &result["current"];
    let p = &result["previous"];
    let score = |audit: &Value| {
        if let Some(note) = reports::history_score_note(audit) {
            return note;
        }
        audit["score"]
            .as_i64()
            .map_or_else(|| "—".into(), |score| score.to_string())
    };
    println!("\nComparing {}", text(&result["domain"]));
    println!(
        "  previous  {}  {}  score {}",
        text(&p["auditId"]),
        local_date(p["date"].as_str().unwrap_or(""), true),
        score(p)
    );
    println!(
        "  current   {}  {}  score {}\n",
        text(&c["auditId"]),
        local_date(c["date"].as_str().unwrap_or(""), true),
        score(c)
    );
    if let Some(change) = result["scoreDelta"].as_i64() {
        println!(
            "  Overall  {} → {}  {} {}",
            p["score"],
            c["score"],
            trend_glyph(change),
            delta(change)
        );
    } else if result["scoringModelChanged"] == true {
        println!("  Score change unavailable across scoring models.");
    } else {
        println!("  Score change unavailable for these audits.");
    }
    if result["engineChanged"] == true {
        println!(
            "  Engine changed: {} → {}. Some differences may come from rule updates rather than the site.",
            text(&result["engineVersions"]["previous"]),
            text(&result["engineVersions"]["current"])
        );
    }
    let differences = result["runDifferences"].as_array().unwrap();
    if !differences.is_empty() {
        println!(
            "{}",
            if result["comparable"] == false {
                "  These audits were not measured the same way, so this diff is not a like-for-like comparison:"
            } else {
                "  These audits covered different amounts of the site:"
            }
        );
        for d in differences {
            println!(
                "    {}: {} → {}",
                text(&d["option"]),
                text(&d["previous"]),
                text(&d["current"])
            );
        }
    }
    println!();
    let mut moved = result["categoryDeltas"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["delta"].as_i64().is_some_and(|delta| delta != 0))
        .collect::<Vec<_>>();
    moved.sort_by_key(|d| d["delta"].as_i64().unwrap_or(0));
    if moved.is_empty() {
        if result["scoreDelta"].is_number() {
            println!("  No category scores changed.\n");
        }
    } else {
        let rows = moved
            .into_iter()
            .map(|d| {
                vec![
                    text(&d["categoryName"]),
                    text(&d["previousScore"]),
                    text(&d["currentScore"]),
                    delta(d["delta"].as_i64().unwrap_or(0)),
                ]
            })
            .collect::<Vec<_>>();
        println!(
            "{}\n",
            table(
                &["Category", "Before", "After", "Change"],
                &[24, 9, 9, 10],
                &rows
            )
        );
    }
    let mut total = 0;
    for (key, label, limit) in [
        ("regressed", "Regressed", 15),
        ("improved", "Improved", 10),
        ("added", "New in this audit", 10),
        ("removed", "No longer measured", 10),
    ] {
        let changes = result[key].as_array().unwrap();
        total += changes.len();
        if changes.is_empty() {
            continue;
        }
        println!("  {label} ({})", changes.len());
        for change in changes.iter().take(limit) {
            let id = text(&change["ruleId"]);
            let from = text(&change["from"]);
            let to = text(&change["to"]);
            match key {
                "regressed" => {
                    println!("    ✗ {id} {from} → {to}");
                    println!(
                        "      {}",
                        text(&change["message"])
                            .chars()
                            .take(100)
                            .collect::<String>()
                    );
                }
                "improved" => println!("    ✓ {id} {from} → {to}"),
                "removed" => println!("    · {id} was {from}"),
                _ => {
                    let glyph = if to == "fail" {
                        "✗"
                    } else if to == "warn" {
                        "⚠"
                    } else {
                        "✓"
                    };
                    let pages = if change["totalPages"].as_u64().unwrap_or(0) > 1 {
                        format!(
                            "on {} of {} pages",
                            change["affectedPages"], change["totalPages"]
                        )
                    } else {
                        String::new()
                    };
                    println!("    {glyph} {id} {pages}");
                }
            }
        }
        if changes.len() > limit {
            println!("    …and {} more", changes.len() - limit);
        }
        println!();
    }
    if total == 0 {
        println!("  No scored rules changed status.\n");
    }
    if let Some(changes) = result["evidenceChanges"].as_object() {
        println!("  Advisory evidence changes");
        for (kind, rows) in changes {
            for row in rows.as_array().into_iter().flatten() {
                println!(
                    "    {} · {} · {} → {}",
                    text(&row["ruleId"]),
                    kind,
                    text(&row["from"]),
                    text(&row["to"])
                );
            }
        }
        println!();
    }
}
fn report_command(args: ReportArgs) -> Result<u8> {
    if args.agent_view() {
        return agent_report_command(args);
    }
    let ReportArgs {
        query,
        list,
        project,
        since,
        format,
        input,
        rule_id,
        ..
    } = args;
    if input.is_some() || rule_id.is_some() {
        return Err(failure(
            "usage",
            "Use a summary JSON format or evidence-json for report input and evidence filters",
            None,
        ));
    }
    let store = Store::open()?;
    if let Some(s) = &since {
        engine::timestamp_millis(s)
            .or_else(|| engine::timestamp_millis(&format!("{s}T00:00:00Z")))
            .ok_or_else(|| failure("usage", format!("Invalid date: {s}"), None))?;
    }
    if query.is_none() || list {
        let audits = store.list_filtered(None, project.as_deref(), since.as_deref(), 100, 0)?;
        if format == "json" {
            println!("{}", serde_json::to_string_pretty(&audits)?)
        } else if format == "json.gz" {
            write_gzip_audit_output(None, false, |writer| {
                Ok(serde_json::to_writer_pretty(writer, &audits)?)
            })?;
        } else if audits.is_empty() {
            println!(
                "{}",
                if project.is_some() || since.is_some() {
                    "No audits match that filter."
                } else {
                    "No audits stored yet. Run `sonjoo audit <url>` to create one."
                }
            );
        } else {
            let rows = audits
                .iter()
                .map(|a| {
                    vec![
                        text(&a["auditId"]),
                        text(&a["startUrl"]).chars().take(38).collect(),
                        a["projectName"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("-")
                            .into(),
                        reports::history_score_note(a).unwrap_or_else(|| {
                            a["overallScore"]
                                .as_i64()
                                .map_or_else(|| "—".into(), |score| score.to_string())
                        }),
                        text(&a["scoringVersion"]).replace("null", "—"),
                        text(&a["pagesAudited"]),
                        local_date(a["startedAt"].as_str().unwrap_or(""), false),
                    ]
                })
                .collect::<Vec<_>>();
            let score_width = rows
                .iter()
                .map(|row| row[3].chars().count() + 2)
                .max()
                .unwrap_or(0)
                .max(8);
            println!(
                "{}",
                table(
                    &["ID", "URL", "Project", "Score", "Model", "Pages", "Date"],
                    &[20, 40, 15, score_width, 8, 7, 25],
                    &rows
                )
            );
        }
        return Ok(0);
    }
    let id = query.unwrap();
    if format == "json.gz" {
        let (mut file, _) = store.spool_gzip_json_report(&id, true)?;
        io::copy(&mut file, &mut io::stdout().lock())?;
        return Ok(0);
    }
    let not_found = || {
        failure(
            "audit-not-found",
            format!("Audit not found: {id}"),
            Some("List what is stored with: sonjoo report --list".into()),
        )
    };
    if format == "json" {
        let (mut file, _) = store
            .spool_json_report(&id)
            .map_err(|error| {
                if error.to_string() == "not-found" {
                    return not_found();
                }
                failure(
                    "export-error",
                    format!("Could not prepare JSON export: {error}"),
                    None,
                )
            })?
            .ok_or_else(not_found)?;
        write_json_stdout(|writer| {
            io::copy(&mut file, writer).map_err(serde_json::Error::io)?;
            Ok(())
        })?;
    } else {
        store
            .write_text_report(&id, "console", 0, &mut io::stdout().lock())
            .map_err(|err| {
                if err.to_string() == "not-found" {
                    not_found()
                } else {
                    failure("export-error", err.to_string(), None)
                }
            })?;
        println!();
    }
    Ok(0)
}
fn agent_report_command(args: ReportArgs) -> Result<u8> {
    use reports::agent::{self, EvidenceFilter};

    let evidence = match (args.format.as_str(), args.rule_id.as_deref()) {
        ("summary-v3-json", None) => None,
        ("evidence-json", Some(rule)) => Some(EvidenceFilter {
            rule,
            url: args.url.as_deref(),
            status: args.status.as_deref(),
            limit: usize::from(args.limit.unwrap_or(3)),
        }),
        _ => return Err(failure("usage", "evidence-json requires --rule-id", None)),
    };
    let result = if let Some(path) = args.input {
        let reader = io::BufReader::new(std::fs::File::open(path)?);
        match evidence {
            Some(filter) => agent::read_evidence(reader, filter)?,
            None => agent::read_summary(reader)?,
        }
    } else if let Some(id) = args
        .query
        .filter(|_| !args.list && args.project.is_none() && args.since.is_none())
    {
        let store = Store::open()?;
        match evidence {
            Some(filter) => store.agent_evidence(&id, filter)?,
            None => store.agent_summary(&id)?,
        }
    } else {
        return Err(failure(
            "usage",
            "Specify an audit ID or --input REPORT.json",
            None,
        ));
    };
    write_json_stdout(|writer| Ok(serde_json::to_writer(writer, &result)?))?;
    Ok(0)
}

fn compare_command(
    target: Option<String>,
    against: Option<String>,
    trend: bool,
    json_mode: bool,
    fail_on_regression: bool,
) -> Result<u8> {
    let target = target.ok_or_else(|| {
        failure(
            "no-target",
            "Specify a domain or URL to compare.",
            Some("sonjoo compare example.com".into()),
        )
    })?;
    let url = url::Url::parse(&if target.contains("://") {
        target
    } else {
        format!("https://{target}")
    })?;
    let domain = url.host_str().unwrap_or("").trim_start_matches("www.");
    let s = Store::open()?;
    let current = s
        .list_ordinary(Some(domain), Some("completed"), 1, 0)?
        .into_iter()
        .next()
        .ok_or_else(|| {
            failure(
                "no-audits",
                format!("No stored audits for {domain}."),
                Some(format!("Run: sonjoo audit https://{domain}")),
            )
        })?;
    if trend {
        let points = s.trend(domain, 20)?;
        if json_mode {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"domain":domain,"trend":points}))?
            )
        } else {
            println!("\nScore history — {domain}\n");
            let mut previous: Option<(&Value, Option<i64>)> = None;
            for p in &points {
                let model = p["scoringVersion"].as_u64();
                let score = p["score"]
                    .as_i64()
                    .filter(|_| p["scoreHeadlineAvailable"] != false);
                let same_model = |before: &Value| {
                    ["scoringVersion", "scoringMethod"]
                        .iter()
                        .all(|key| before[*key] == p[*key])
                };
                let comparable =
                    p["scoreScopeComparable"] != false && p["scoreState"] != "incomplete";
                if previous.is_none_or(|(before, _)| !same_model(before)) {
                    println!(
                        "  Scoring model {}",
                        model.map_or_else(|| "unrecorded".into(), |model| model.to_string()),
                    );
                }
                let date = local_date(p["date"].as_str().unwrap_or(""), true);
                if let Some(note) = reports::history_score_note(p) {
                    println!("  {date}    {note}");
                } else if let Some(score) = score {
                    let bar = "█".repeat(((score as f64 / 4.).round() as usize).max(1));
                    let movement = previous
                        .filter(|(before, _)| comparable && same_model(before))
                        .and_then(|(_, before)| before)
                        .map(|before| score - before);
                    println!(
                        "  {date}  {score:>3}  {bar}{}",
                        movement
                            .map(|d| format!("  {} {}", trend_glyph(d), delta(d)))
                            .unwrap_or_default()
                    );
                } else {
                    println!("  {date}    —");
                }
                previous = Some((p, score.filter(|_| comparable)));
            }
            println!();
        }
        return Ok(0);
    }
    let (cmp,differences)=s.compare_with_settings(current["auditId"].as_str().unwrap(),against.as_deref()).map_err(|_|if let Some(id)=&against{failure("audit-not-found",format!("Audit not found: {id}"),Some("List what is stored with: sonjoo report --list".into()))}else{failure("nothing-to-compare",format!("Only one stored audit for {domain}, so there is nothing to compare against."),Some(format!("Run another: sonjoo audit https://{domain}")))})?;
    let comparable = cmp["comparisonCoverage"]["comparable"]
        .as_bool()
        .unwrap_or_else(|| {
            cmp["scoringModelChanged"] != true && !differences.iter().any(|d| d["material"] == true)
        });
    let mut result = json!({"domain":domain,"current":{"auditId":cmp["current"]["auditId"],"score":cmp["current"]["overallScore"],"date":cmp["current"]["startedAt"],"scoringVersion":cmp["current"]["scoringVersion"]},"previous":{"auditId":cmp["previous"]["auditId"],"score":cmp["previous"]["overallScore"],"date":cmp["previous"]["startedAt"],"scoringVersion":cmp["previous"]["scoringVersion"]},"scoreDelta":cmp["scoreDelta"],"engineChanged":cmp["engineChanged"],"scoringModelChanged":cmp["scoringModelChanged"],"comparable":comparable,"runDifferences":differences,"engineVersions":{"current":cmp["current"]["engineVersion"],"previous":cmp["previous"]["engineVersion"]},"categoryDeltas":cmp["categoryDeltas"],"regressed":cmp["rules"]["regressed"],"improved":cmp["rules"]["improved"],"added":cmp["rules"]["added"],"removed":cmp["rules"]["removed"]});
    for label in ["current", "previous"] {
        for field in ["scoreState", "scoreHeadlineAvailable", "scoreReliability"] {
            if let Some(value) = cmp[label].get(field) {
                result[label][field] = value.clone();
            }
        }
    }
    for key in ["evidenceChanges", "ruleChanges"] {
        if let Some(changes) = cmp.get(key) {
            result[key] = changes.clone();
        }
    }
    if json_mode {
        println!("{}", serde_json::to_string_pretty(&result)?)
    } else {
        comparison_table(&result);
    }
    if fail_on_regression && !comparable {
        let note = "  Not failing on regression: the two audits were measured differently, so any difference is not attributable to the site.";
        if json_mode {
            eprintln!("{note}")
        } else {
            println!("{note}")
        }
    }
    Ok(u8::from(
        fail_on_regression
            && comparable
            && (result["scoreDelta"].as_i64().unwrap_or(0) < 0
                || result["regressed"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())),
    ))
}
fn doctor(verbose: bool) -> Result<u8> {
    let store = Store {
        path: storage::home().join("audits.db"),
    };
    let browser = sonjoo::browser::discover_executable().ok();
    println!("Sonjoo Doctor");
    updates::doctor();
    println!("  ✓ Rust engine {}", env!("CARGO_PKG_VERSION"));
    let stats = if store.path.try_exists()? {
        let stats = store.inspect_history(verbose)?;
        println!("  ✓ SQLite history: {}", store.path.display());
        stats
    } else {
        println!("  SQLite history not created yet: {}", store.path.display());
        None
    };
    println!("  ✓ Dashboard embedded in the executable");
    match browser {
        Some(path) => println!("  ✓ Chromium: {}", path.display()),
        None => println!(
            "  ⚠ Install Google Chrome, Microsoft Edge or Chromium for browser measurements"
        ),
    }
    println!(
        "  ✓ {} rules across {} categories",
        engine::rule_count(),
        engine::categories().len()
    );
    println!("Agent skill · sonjoo-audit");
    for line in skill::diagnostics(&std::env::current_dir()?, std::env::home_dir().as_deref()) {
        println!("  {line}");
    }
    if let Some(stats) = stats {
        println!("{}", serde_json::to_string_pretty(&stats)?);
    }
    Ok(0)
}
fn db_command(command: DbCommands) -> Result<u8> {
    match command {
        DbCommands::Stats { verbose } => {
            fn bytes(n: u64) -> String {
                if n == 0 {
                    return "0 B".into();
                }
                let unit = ((n as f64).ln() / 1024f64.ln()).floor().min(3.) as usize;
                format!(
                    "{:.1} {}",
                    n as f64 / 1024f64.powi(unit as i32),
                    ["B", "KB", "MB", "GB"][unit]
                )
            }
            let home = storage::home();
            println!("Sonjoo Database Statistics\n");
            if !home.exists() {
                println!(
                    "No Sonjoo data found.\nExpected location: {}\n",
                    home.display()
                );
                return Ok(0);
            }
            println!("Audits Database:");
            let db = home.join("audits.db");
            if db.is_file() {
                println!("  Size: {}", bytes(std::fs::metadata(&db)?.len()));
                if verbose {
                    let stats = Store::at(db)?.stats()?;
                    for (key, label) in [
                        ("audits", "Audits"),
                        ("audit_results", "Results"),
                        ("audit_comparisons", "Comparisons"),
                    ] {
                        println!("  {label}: {}", stats[key]);
                    }
                }
            } else {
                println!("  Not created yet");
            }
            println!("\nLink Cache:");
            let cache = home.join("link-cache.db");
            if cache.is_file() {
                println!("  Size: {}", bytes(std::fs::metadata(cache)?.len()));
            } else {
                println!("  Not created yet");
            }
        }
    }
    Ok(0)
}
struct CliSignals(Vec<signal_hook::SigId>);
impl CliSignals {
    fn register(cancel: Arc<AtomicBool>) -> Result<Self> {
        let mut guard = Self(Vec::new());
        for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
            guard
                .0
                .push(signal_hook::flag::register(signal, cancel.clone())?);
        }
        Ok(guard)
    }
}
impl Drop for CliSignals {
    fn drop(&mut self) {
        for id in self.0.drain(..) {
            signal_hook::low_level::unregister(id);
        }
    }
}
fn main() {
    let cli = Cli::parse();
    let agent_view = match &cli.command {
        Commands::Audit(args) => args.summary,
        Commands::Report(args) => args.agent_view(),
        _ => false,
    };
    let machine = agent_view
        || match &cli.command {
            Commands::Audit(a) => a
                .format
                .map(|f| matches!(f, Format::Json))
                .unwrap_or(a.json),
            Commands::Analyze { json, .. }
            | Commands::Compare { json, .. }
            | Commands::Config { json, .. }
            | Commands::Explain { json, .. } => *json,
            Commands::Report(args) => args.format == "json",
            _ => false,
        };
    let serve = matches!(&cli.command, Commands::Serve { .. });
    let cancel = Arc::new(AtomicBool::new(false));
    let signals = if matches!(
        &cli.command,
        Commands::Logs(_) | Commands::Audit(_) | Commands::Crawl { .. } | Commands::Analyze { .. }
    ) {
        match CliSignals::register(cancel.clone()) {
            Ok(guard) => Some(guard),
            Err(e) => {
                eprintln!("Cannot install cancellation handlers: {e}");
                std::process::exit(2)
            }
        }
    } else {
        None
    };
    let code = match run(cli.command, cancel.clone()) {
        Ok(code) => code,
        Err(error) => {
            if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                if machine {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(
                            &json!({"error":true,"code":"aborted","message":"Audit cancelled"})
                        )
                        .unwrap()
                    );
                } else {
                    eprintln!("Audit cancelled.");
                }
                let _ = io::stdout().flush();
                let _ = io::stderr().flush();
                drop(signals);
                std::process::exit(130)
            }
            let known = error.downcast_ref::<Failure>();
            let mut envelope = if let Some(known) = known {
                sonjoo::errors::typed(known.code, &known.message, known.hint.as_deref())
            } else {
                sonjoo::errors::classify_message(&error.to_string())
            };
            if machine {
                if agent_view {
                    envelope =
                        sonjoo::errors::agent_error(envelope["code"].as_str().unwrap_or("unknown"));
                }
                envelope["error"] = json!(true);
                envelope["timestamp"] = json!(engine::now());
                println!("{}", serde_json::to_string_pretty(&envelope).unwrap());
            } else {
                eprintln!(
                    "Error: {}",
                    envelope["message"].as_str().unwrap_or("Unknown error")
                );
                if let Some(h) = envelope["hint"].as_str() {
                    eprintln!("  {h}");
                }
            }
            if serve { 1 } else { 2 }
        }
    };
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();
    drop(signals);
    std::process::exit(if cancel.load(std::sync::atomic::Ordering::SeqCst) {
        130
    } else {
        code.into()
    });
}
#[cfg(test)]
mod interface_tests {
    use super::*;
    #[test]
    fn output_target_matches_executed_source() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/output-target-reference.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let cli = &case["cli"];
            let format = cli["format"]
                .as_str()
                .map(|f| Format::from_str(f, true).unwrap());
            let (format, path) = resolve_output_target(
                format,
                cli["json"] == true,
                cli["output"].as_str().map(PathBuf::from),
                &case["config"],
            );
            let mut actual = json!({"format":format});
            if let Some(path) = path {
                actual["path"] = json!(path);
            }
            assert_eq!(actual, case["expected"], "{}", case["name"]);
        }
    }
    #[test]
    fn browser_flags_enable_optional_measurements() {
        for (flags, expected) in [
            (vec![], (false, false, false)),
            (vec!["--cwv"], (true, false, false)),
            (vec!["--render"], (true, false, false)),
            (vec!["--mobile"], (true, true, false)),
            (vec!["--simulate-interaction"], (true, false, true)),
        ] {
            let mut args = vec!["sonjoo", "audit", "https://example.com/"];
            args.extend(flags);
            let Cli {
                command: Commands::Audit(a),
            } = Cli::try_parse_from(args).unwrap()
            else {
                panic!("audit")
            };
            assert_eq!(
                resolve_browser_render(a.cwv, a.render, a.mobile, a.simulate_interaction),
                expected
            );
        }
    }
    #[test]
    fn discovery_flags_respect_crawl_and_resume_modes() {
        let url = "https://example.com/";
        assert!(Cli::try_parse_from(["sonjoo", "audit", url, "--discover-sitemaps"]).is_err());
        assert!(
            Cli::try_parse_from(["sonjoo", "audit", url, "--crawl", "--discover-sitemaps"]).is_ok()
        );
        let parsed =
            Cli::try_parse_from(["sonjoo", "crawl", url, "--discover-sitemaps", "--render"])
                .unwrap();
        assert!(matches!(
            parsed.command,
            Commands::Crawl {
                discover_sitemaps: true,
                render: true,
                ..
            }
        ));
        for flag in [
            "--discover-sitemaps",
            "--no-discover-sitemaps",
            "--render",
            "--no-render",
        ] {
            assert!(
                Cli::try_parse_from(["sonjoo", "crawl", "--resume", "saved-id", flag]).is_err()
            );
        }
    }
    #[test]
    fn fresh_audit_defaults_and_static_override() {
        let config = config::default_config();
        let opts = AuditOptions::from_config("https://example.com/".into(), &config).unwrap();
        assert_eq!(opts.max_pages, 50);
        assert!(opts.measure_cwv);
        let Cli {
            command: Commands::Audit(a),
        } = Cli::try_parse_from([
            "sonjoo",
            "audit",
            "https://example.com/",
            "--crawl",
            "--no-render",
            "--no-discover-sitemaps",
        ])
        .unwrap()
        else {
            panic!("audit")
        };
        assert_eq!(
            sitemap_override(a.discover_sitemaps, a.no_discover_sitemaps),
            Some(false)
        );
        assert_eq!(
            resolve_browser_render(
                a.cwv,
                a.render || (!a.no_render && opts.measure_cwv),
                a.mobile,
                a.simulate_interaction
            ),
            (false, false, false)
        );
        let config = json!({"crawler":{"render":false,"max_pages":7}});
        let opts = AuditOptions::from_config("https://example.com/".into(), &config).unwrap();
        assert_eq!(opts.max_pages, 7);
        assert!(!opts.measure_cwv);
    }
    #[test]
    fn fractional_config_capacities() {
        assert!(
            AuditOptions::from_config(
                "https://example.com/".into(),
                &json!({"crawler":{"max_pages":1.5}})
            )
            .is_err()
        );
        let config = json!({"crawler":{"max_pages":2,"concurrency":1.5,"timeout_ms":1000.5},"output":{"save":false}});
        let opts = AuditOptions::from_config("https://example.com/".into(), &config).unwrap();
        assert_eq!(
            (opts.max_pages, opts.concurrency, opts.timeout),
            (2, 2, 1000)
        );
        assert_eq!(config["crawler"]["timeout_ms"], 1000.5);
        assert!(!opts.save);
    }

    #[test]
    fn plain_json_publication_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        for previous in [None, Some(b"complete")] {
            if let Some(data) = previous {
                std::fs::write(&path, data).unwrap();
            }
            assert!(
                write_audit_json_output(Some(&path), false, false, |writer| {
                    for _ in 0..3 {
                        writer.write_all(&[1; 8192])?;
                    }
                    Err(io::Error::from(io::ErrorKind::StorageFull).into())
                })
                .is_err()
            );
            assert_eq!(std::fs::read(&path).ok(), previous.map(|b| b.to_vec()));
        }
        let other = dir.path().join("summary.json");
        assert!(
            write_audit_json_output(Some(&other), true, false, |writer| {
                std::fs::write(&other, "competitor")?;
                Ok(writer.write_all(b"{}")?)
            })
            .is_err()
        );
        assert_eq!(std::fs::read(&other).unwrap(), b"competitor");
        assert_eq!(dir.path().read_dir().unwrap().count(), 2);
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(write_audit_json_output(Some(&link), false, false, |_| Ok(())).is_err());
            assert!(link.is_symlink());
        }
        write_audit_json_output(Some(&path), false, false, |w| Ok(w.write_all(b"{}")?)).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"{}");
    }
    #[test]
    fn failed_report_flush_keeps_previous_bytes() {
        struct FailFlush<'a>(&'a mut std::fs::File);
        impl Write for FailFlush<'_> {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.write(bytes)
            }
            fn flush(&mut self) -> io::Result<()> {
                Err(io::Error::from(io::ErrorKind::StorageFull))
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        for previous in [None, Some(b"complete")] {
            if let Some(data) = previous {
                std::fs::write(&path, data).unwrap();
            }
            let error = publish_report(&path, false, |file| {
                let mut writer = io::BufWriter::new(FailFlush(file));
                writer.write_all(b"{}")?;
                Ok(writer.flush()?)
            })
            .unwrap_err();
            assert_eq!(
                error.downcast_ref::<io::Error>().unwrap().kind(),
                io::ErrorKind::StorageFull
            );
            assert_eq!(std::fs::read(&path).ok(), previous.map(|b| b.to_vec()));
            assert_eq!(
                dir.path().read_dir().unwrap().count(),
                usize::from(previous.is_some())
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn failed_report_rename_keeps_previous_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        for previous in [None, Some(b"complete")] {
            if let Some(data) = previous {
                std::fs::write(&path, data).unwrap();
            }
            let error = write_audit_json_output(Some(&path), false, false, |writer| {
                writer.write_all(b"{}")?;
                // An unlinked temporary file can flush and sync but cannot be renamed.
                let temp = dir
                    .path()
                    .read_dir()?
                    .flatten()
                    .find(|e| e.path() != path)
                    .unwrap();
                std::fs::remove_file(temp.path())?;
                Ok(())
            })
            .unwrap_err();
            assert_eq!(
                error.downcast_ref::<io::Error>().unwrap().kind(),
                io::ErrorKind::NotFound
            );
            assert_eq!(std::fs::read(&path).ok(), previous.map(|b| b.to_vec()));
        }
    }

    #[test]
    fn gzip_output_preserves_destination_on_failure_and_honors_no_clobber() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("report.json.gz");
        std::fs::write(&path, "original").unwrap();
        let result = write_gzip_audit_output(Some(&path), false, |writer| {
            writer.write_all(br#"{"partial": true}"#)?;
            Err(io::Error::from(io::ErrorKind::StorageFull).into())
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        let result = write_gzip_audit_output(Some(&path), true, |writer| {
            writer.write_all(br#"{"complete": true}"#)?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert_eq!(directory.path().read_dir().unwrap().count(), 1);
    }
}
