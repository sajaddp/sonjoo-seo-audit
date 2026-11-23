use anyhow::{bail, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use seo_audit_with_rust::{
    engine::{self, AuditOptions},
    reports, server,
    storage::Store,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};
#[derive(Parser)]
#[command(
    name = "seo-audit-with-rust",
    version,
    about = "SEO Audit with Rust — native SEOmator reference port",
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
    Html,
    Markdown,
    Llm,
}
impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Json => "json",
            Self::Html => "html",
            Self::Markdown => "markdown",
            Self::Llm => "llm",
        }
    }
}
#[derive(Args)]
struct AuditArgs {
    url: String,
    #[arg(short = 'c', long, value_delimiter = ',')]
    categories: Vec<String>,
    #[arg(short = 'f', long, value_enum, default_value = "console")]
    format: Format,
    #[arg(short = 'j', long)]
    json: bool,
    #[arg(short = 'o', long)]
    output: Option<PathBuf>,
    #[arg(long)]
    crawl: bool,
    #[arg(short='m',long,default_value_t=10,value_parser=clap::value_parser!(u16).range(1..=1000))]
    max_pages: u16,
    #[arg(long,default_value_t=3,value_parser=clap::value_parser!(u8).range(1..=20))]
    concurrency: u8,
    #[arg(long,default_value_t=30000,value_parser=clap::value_parser!(u32).range(1000..=120000))]
    timeout: u32,
    #[arg(long)]
    no_cwv: bool,
    #[arg(long)]
    cwv: bool,
    #[arg(long)]
    render: bool,
    #[arg(long)]
    mobile: bool,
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
    #[arg(long)]
    json_report: bool,
    #[arg(long,default_value_t=70,value_parser=clap::value_parser!(u8).range(0..=100))]
    fail_under: u8,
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
#[derive(Subcommand)]
enum Commands {
    /// Fetch and store crawl pages without running audit rules
    Crawl {
        url: String,
        #[arg(short='m',long,default_value_t=10,value_parser=clap::value_parser!(u16).range(1..=1000))]
        max_pages: u16,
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
        staging: bool,
        #[arg(long,default_value_t=70,value_parser=clap::value_parser!(u8).range(0..=100))]
        fail_under: u8,
    },
    /// Run an SEO audit on a URL
    Audit(AuditArgs),
    /// Run the loopback web dashboard
    Serve {
        #[arg(short = 'p', long, default_value_t = 7360)]
        port: u16,
        #[arg(long)]
        no_open: bool,
        #[arg(short = 'v', long)]
        verbose: bool,
    },
    /// View saved reports (or list them)
    Report {
        query: Option<String>,
        #[arg(long)]
        list: bool,
        #[arg(long,default_value="table",value_parser=["table","json"])]
        format: String,
    },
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
    /// Describe a reference rule and its weight
    Explain {
        rule_id: Option<String>,
        #[arg(long,num_args=0..=1,default_missing_value="*")]
        list: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Check local development setup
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
    Doctor {
        #[arg(short = 'v', long)]
        verbose: bool,
    },
}
#[derive(Subcommand)]
enum DbCommands {
    Stats {
        #[arg(short = 'v', long)]
        verbose: bool,
    },
}
fn emit(value: &Value, format: &str, path: Option<PathBuf>) -> Result<()> {
    let text = reports::render(value, format)?;
    if let Some(path) = path {
        std::fs::write(&path, text)?;
        eprintln!("Report saved to: {}", path.display());
    } else {
        println!("{text}");
    }
    Ok(())
}
fn run(command: Commands) -> Result<u8> {
    match command {
        Commands::Crawl {
            url,
            max_pages,
            output,
            verbose,
        } => {
            let opts = AuditOptions {
                url,
                crawl: true,
                max_pages: max_pages as usize,
                ..AuditOptions::default()
            };
            let collected = engine::collect_pages(&opts, Arc::new(AtomicBool::new(false)), |v| {
                if verbose {
                    eprintln!("{v}")
                }
            })?;
            let (id, path) =
                seo_audit_with_rust::crawl_store::save(&opts, &collected, output.as_deref())?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({"crawlId":id,"pagesCrawled":collected.pages.len(),"path":path})
                )?
            );
            Ok(0)
        }
        Commands::Analyze {
            crawl_id,
            latest,
            categories,
            json,
            no_save,
            staging,
            fail_under,
        } => {
            if crawl_id.is_some() && latest {
                bail!("Use a crawl ID or --latest, not both");
            }
            if crawl_id.is_none() && !latest {
                bail!("Specify a crawl ID or --latest");
            }
            let (mut opts, collected) =
                seo_audit_with_rust::crawl_store::load(crawl_id.as_deref())?;
            for category in &categories {
                if !engine::categories().iter().any(|c| c["id"] == *category) {
                    bail!("Unknown category {category}");
                }
            }
            opts.categories = categories;
            opts.staging = staging;
            let mut result = engine::analyze_contexts(
                &opts,
                collected,
                Arc::new(AtomicBool::new(false)),
                |_| {},
            )?;
            let score = result["overallScore"].as_u64().unwrap_or(0);
            let code = if score < (fail_under as u64) { 1 } else { 0 };
            result["gate"] = json!({"failUnder":fail_under,"score":score,"failedCiRules":[],"unevaluated":[],"exitCode":code});
            if code == 1 {
                result["gate"]["reason"] =
                    json!(format!("score {score} is below fail-under {fail_under}"));
            }
            if !no_save {
                let id = Store::open()?.save(&result, "cli")?;
                eprintln!("Saved as {id}");
            }
            emit(&result, if json { "json" } else { "console" }, None)?;
            Ok(code)
        }
        Commands::Audit(a) => {
            if a.min_coverage.is_some() && !a.crawl {
                bail!("--min-coverage requires --crawl");
            }
            let discovered_config = std::env::current_dir()?
                .ancestors()
                .any(|p| p.join("seomator.toml").is_file());
            if a.config.is_some() || discovered_config {
                bail!("TOML configuration is not yet implemented in the Rust port; pass explicit audit options");
            }
            let valid = engine::categories()
                .iter()
                .map(|c| c["id"].as_str().unwrap().to_string())
                .collect::<Vec<_>>();
            for c in &a.categories {
                if !valid.contains(c) {
                    bail!("Invalid category {c}. Valid: {}", valid.join(", "));
                }
            }
            let opts = AuditOptions {
                url: a.url,
                crawl: a.crawl,
                max_pages: if a.crawl { a.max_pages as usize } else { 1 },
                concurrency: if a.crawl { a.concurrency as usize } else { 1 },
                timeout: a.timeout as u64,
                measure_cwv: !a.no_cwv && (a.cwv || a.render || a.mobile || a.simulate_interaction),
                mobile: a.mobile,
                simulate_interaction: a.simulate_interaction,
                categories: a.categories,
                save: !a.no_save,
                staging: a.staging,
                refresh: a.refresh,
                ignore_crawl_delay: a.ignore_crawl_delay,
                max_duration: a.max_duration,
            };
            let cancel = Arc::new(AtomicBool::new(false));
            let mut result = engine::audit(&opts, cancel, |state| {
                if a.verbose {
                    eprintln!("{}", state);
                }
            })?;
            let score = result["overallScore"].as_u64().unwrap_or(0);
            let coverage = if let Some(min) = a.min_coverage {
                if !a.crawl {
                    bail!("--min-coverage requires --crawl");
                }
                let attempted = result["coverage"]["attempted"].as_u64().unwrap_or(1);
                let measured = result["crawledPages"].as_u64().unwrap_or(0);
                let percent = if attempted > 0 {
                    (measured as f64 / attempted as f64 * 100.).floor()
                } else {
                    0.
                };
                Some(
                    json!({"minCoverage":min,"measured":measured,"attempted":attempted,"percent":percent,"passed":percent>=min as f64}),
                )
            } else {
                None
            };
            let code = if score < (a.fail_under as u64)
                || coverage.as_ref().is_some_and(|c| c["passed"] == false)
            {
                1
            } else {
                0
            };
            let mut gate = json!({"failUnder":a.fail_under,"score":score,"failedCiRules":[],"unevaluated":[],"exitCode":code});
            if let Some(c) = coverage {
                gate["coverage"] = c;
            }
            if code == 1 {
                let mut reasons = Vec::new();
                if gate["coverage"]["passed"] == false {
                    reasons.push(format!(
                        "measured {} of {} pages; min-coverage {}",
                        gate["coverage"]["measured"],
                        gate["coverage"]["attempted"],
                        gate["coverage"]["minCoverage"]
                    ));
                }
                reasons.push(if score < a.fail_under as u64 {
                    format!("score {score} is below fail-under {}", a.fail_under)
                } else {
                    format!("score {score} passed fail-under {}", a.fail_under)
                });
                gate["reason"] = json!(reasons.join("; "));
            }
            result["gate"] = gate;
            if opts.save {
                let id = Store::open()?.save(&result, "cli")?;
                eprintln!("Saved as {id}");
            }
            if a.json_report || a.save {
                let dir = seo_audit_with_rust::storage::home().join("reports");
                std::fs::create_dir_all(&dir)?;
                std::fs::write(
                    dir.join(format!("{}.json", seo_audit_with_rust::storage::id())),
                    serde_json::to_vec_pretty(&result)?,
                )?;
            }
            emit(
                &result,
                if a.json { "json" } else { a.format.name() },
                a.output,
            )?;
            Ok(code)
        }
        Commands::Serve { port, no_open, .. } => {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(server::serve(port, no_open))?;
            Ok(0)
        }
        Commands::Report {
            query,
            list,
            format,
        } => {
            let store = Store::open()?;
            let query = query.filter(|_| !list);
            if let Some(q) = query {
                let detail = store.detail(&q).or_else(|_| {
                    let ss = store.list(Some(&q), 1, 0)?;
                    let id = ss
                        .first()
                        .and_then(|s| s["auditId"].as_str())
                        .ok_or_else(|| anyhow::anyhow!("No saved audit for {q}"))?;
                    store.detail(id)
                })?;
                if format == "json" {
                    println!("{}", serde_json::to_string_pretty(&detail)?);
                } else {
                    emit(&detail["result"], "console", None)?;
                }
            } else {
                let ss = store.list(None, 200, 0)?;
                if format == "json" {
                    println!("{}", serde_json::to_string_pretty(&ss)?);
                } else {
                    println!(
                        "Audit ID                       Domain                       Score  Pages"
                    );
                    for s in ss {
                        println!(
                            "{}  {:<28} {:>3}  {}",
                            s["auditId"].as_str().unwrap(),
                            s["domain"].as_str().unwrap(),
                            s["overallScore"],
                            s["pagesAudited"]
                        );
                    }
                }
            }
            Ok(0)
        }
        Commands::Compare {
            domain,
            against,
            trend,
            json,
            fail_on_regression,
        } => {
            let s = Store::open()?;
            let latest = s.list(domain.as_deref(), 1, 0)?;
            let current = latest
                .first()
                .ok_or_else(|| anyhow::anyhow!("No saved audit"))?;
            let value = if trend {
                json!(s.trend(current["domain"].as_str().unwrap(), 100)?)
            } else {
                s.compare(current["auditId"].as_str().unwrap(), against.as_deref())?
            };
            if json || trend {
                println!("{}", serde_json::to_string_pretty(&value)?);
            } else {
                println!("Score change: {}", value["scoreDelta"]);
                println!(
                    "Regressed: {} · Improved: {}",
                    value["rules"]["regressed"].as_array().unwrap().len(),
                    value["rules"]["improved"].as_array().unwrap().len()
                );
            }
            Ok(
                if fail_on_regression
                    && !trend
                    && (value["scoreDelta"].as_i64().unwrap_or(0) < 0
                        || !value["rules"]["regressed"].as_array().unwrap().is_empty())
                {
                    1
                } else {
                    0
                },
            )
        }
        Commands::Explain {
            rule_id,
            list,
            json,
        } => {
            let rules = engine::registry();
            if let Some(filter) = list {
                let selected = rules
                    .into_iter()
                    .filter(|r| filter == "*" || r["category"] == filter)
                    .collect::<Vec<_>>();
                if json {
                    println!("{}", serde_json::to_string_pretty(&selected)?);
                } else {
                    for r in selected {
                        println!(
                            "{}  {}",
                            r["id"].as_str().unwrap(),
                            r["name"].as_str().unwrap()
                        );
                    }
                }
            } else {
                let id = rule_id.ok_or_else(|| anyhow::anyhow!("Specify a rule ID or --list"))?;
                let r = rules
                    .into_iter()
                    .find(|r| r["id"] == id)
                    .ok_or_else(|| anyhow::anyhow!("Unknown rule: {id}"))?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&r)?);
                } else {
                    println!(
                        "{} ({})\n{}\nCategory: {} · Weight: {} · Advisory: {}",
                        r["name"].as_str().unwrap(),
                        id,
                        r["description"].as_str().unwrap(),
                        r["category"].as_str().unwrap(),
                        r["weight"],
                        r["advisory"] == true
                    );
                }
            }
            Ok(0)
        }
        Commands::SelfCommand { .. } => {
            println!("SEO Audit with Rust Doctor\nRust engine: {}\nReference: 8.0.1 / f43ba12\nRules: 398 · Categories: 20\nSQLite: bundled\nDashboard assets: {}\nBrowser measurements: unavailable in this development port",env!("CARGO_PKG_VERSION"),if std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"),"/web/dist/index.html")).is_file(){"available"}else{"missing"});
            Store::open()?;
            Ok(0)
        }
        Commands::Db { .. } => {
            let s = Store::open()?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({"path":s.path,"audits":s.list(None,1000000,0)?.len(),"domains":s.domains()?.len()})
                )?
            );
            Ok(0)
        }
    }
}
fn main() {
    let cli = Cli::parse();
    let code = match run(cli.command) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "{}",
                json!({"error":true,"code":"runtime","message":e.to_string(),"timestamp":engine::now()})
            );
            2
        }
    };
    std::process::exit(code.into());
}
