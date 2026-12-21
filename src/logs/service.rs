use super::*;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(clap::Subcommand)]
pub enum Command {
    /// Inspect a masked sample without storing events.
    Preview {
        project: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        options: Options,
    },
    /// Import or resume a series of local access logs.
    Import {
        project: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        #[command(flatten)]
        options: Options,
    },
    /// Inspect log frequency, HTTP outcomes, crawl patterns and cost. Offline by default.
    Crawlers {
        project: String,
        #[command(flatten)]
        query: activity::Query,
    },
    /// Save a URL list, CSV or Website Audit inventory in this project.
    Dataset {
        project: String,
        #[command(flatten)]
        dataset: coverage::DatasetInput,
    },
    /// Compare observed requests with a saved URL dataset.
    Coverage {
        project: String,
        #[command(flatten)]
        coverage: coverage::Query,
    },
    /// Remove one dataset without deleting log events or the source audit.
    RemoveDataset {
        project: String,
        name: String,
        #[arg(long, required = true)]
        confirm: bool,
    },
    /// Confirm exclusion of an overlapping prefix, or count it again.
    Overlap {
        project: String,
        source: i64,
        #[arg(long, required=true,action=clap::ArgAction::Set)]
        exclude: bool,
    },
    /// Print aggregate project statistics as redacted JSON.
    Status { project: String },
    /// Permanently remove a local log project.
    Delete {
        project: String,
        #[arg(long, required = true)]
        confirm: bool,
    },
}

pub(super) fn root() -> PathBuf {
    crate::storage::home().join("logs")
}

pub fn command(action: Command, cancel: &AtomicBool) -> Result<u8> {
    let result = match action {
        Command::Preview {
            project,
            files,
            options,
        } => Project::acquire(&root(), &project)?.preview(&files, &options, cancel)?,
        Command::Import {
            project,
            files,
            options,
        } => {
            Project::acquire(&root(), &project)?.import(&files, &options, cancel, &|progress| {
                eprintln!(
                    "File {}/{} · {} decoded bytes · {} events · {} malformed",
                    progress.file,
                    progress.files,
                    progress.decoded_bytes,
                    progress.events,
                    progress.malformed
                )
            })?
        }
        Command::Crawlers { project, query } => {
            Project::acquire(&root(), &project)?.crawlers(&query, cancel)?
        }
        Command::Dataset { project, dataset } => {
            Project::acquire(&root(), &project)?.ingest(dataset, cancel, &|p| {
                eprintln!("{} inventory rows processed", p.events)
            })?
        }
        Command::Coverage { project, coverage } => {
            Project::acquire(&root(), &project)?.coverage(&coverage, cancel)?
        }
        Command::RemoveDataset {
            project,
            name,
            confirm,
        } => {
            ensure!(confirm, "Deletion requires --confirm");
            Project::acquire(&root(), &project)?.remove_dataset(&name)?
        }
        Command::Overlap {
            project,
            source,
            exclude,
        } => Project::acquire(&root(), &project)?.overlap(source, exclude)?,
        Command::Status { project } => Project::acquire(&root(), &project)?.status()?,
        Command::Delete { project, confirm } => {
            ensure!(confirm, "Deletion requires --confirm");
            Project::acquire(&root(), &project)?.delete()?
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(match result["state"].as_str() {
        Some("complete" | "deleted") => 0,
        Some("cancelled") => 130,
        _ => 1,
    })
}

struct Job {
    project: String,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    transfer: bool,
    worker: JoinHandle<Result<Value>>,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: String,
    project: String,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    options: Options,
    #[serde(default)]
    confirm: bool,
    #[serde(default)]
    background: bool,
    checksum: Option<String>,
    preferences: Option<display::Preferences>,
    source: Option<i64>,
    exclude: Option<bool>,
    #[serde(default)]
    query: activity::Query,
    #[serde(default)]
    dataset: coverage::DatasetInput,
    #[serde(default)]
    coverage: coverage::Query,
}

// A browser or agent may only select names from a dedicated operator-populated inbox.
fn input(name: &str) -> Result<PathBuf> {
    ensure!(
        !name.is_empty()
            && !name.starts_with('.')
            && !name.contains(['/', ':', '\\'])
            && name.len() <= 255,
        "Expected an inbox filename"
    );
    let inbox = crate::storage::home().join("log-input");
    ensure!(
        inbox.symlink_metadata().is_ok_and(|m| m.is_dir()),
        "Create the log-input directory and add access logs first"
    );
    Ok(inbox.join(name))
}

fn projects(root: &Path) -> Result<Vec<String>> {
    match root.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        meta => ensure!(meta?.is_dir(), "Expected a local directory"),
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let filename = entry.file_name();
        if let Some(name) = filename
            .to_str()
            .and_then(|s| s.strip_prefix("project-"))
            .and_then(|s| s.strip_suffix(".db"))
            && valid_name(name)
            && entry.file_type()?.is_file()
        {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

#[test]
fn list_only_local_project_databases() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("logs");
    assert!(projects(&root)?.is_empty());
    fs::create_dir(&root)?;
    for file in [
        "project-z.db",
        "project-a_1.db",
        "project-B.db",
        "project-z.db-wal",
        ".lock",
    ] {
        File::create(root.join(file))?;
    }
    fs::create_dir(root.join("project-dir.db"))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("project-z.db"), root.join("project-link.db"))?;
    assert_eq!(projects(&root)?, ["a_1", "z"]);
    Ok(())
}

pub(crate) fn request(value: Value) -> Result<Value> {
    if value == json!({"action":"list"}) {
        return Ok(json!({"projects":projects(&root())?}));
    }
    let Request {
        action,
        project,
        files,
        options,
        query,
        mut dataset,
        background,
        preferences,
        checksum,
        coverage,
        confirm,
        source,
        exclude,
    } = serde_json::from_value(value).context("Invalid log request")?;
    if action == "dataset"
        && let Some(path) = dataset.file.as_ref()
    {
        dataset.file = Some(input(path.to_str().context("Expected an inbox filename")?)?);
    }
    if action == "dataset" {
        for member in &mut dataset.members {
            *member = input(member.to_str().context("Expected an inbox filename")?)?;
        }
    }
    let mut slot = JOB
        .try_lock()
        .map_err(|_| anyhow::anyhow!("Log operation busy"))?;
    if let Some(job) = slot.as_ref() {
        if !job.worker.is_finished() {
            ensure!(
                job.project == project && matches!(action.as_str(), "status" | "cancel"),
                "Log import busy"
            );
            if action == "cancel" {
                job.cancel.store(true, Ordering::Relaxed);
            }
            return Ok(json!({"state":"running","progress":job.progress.lock().unwrap().clone()}));
        }
        let job = slot.take().unwrap();
        let result = job
            .worker
            .join()
            .map_err(|_| anyhow::anyhow!("Log worker interrupted"))?;
        if job.project == project && matches!(action.as_str(), "status" | "cancel") {
            if job.transfer {
                return result;
            }
            // The CLI may have changed or deleted the project since the worker exited.
            result?;
        }
    }
    let store = Project::acquire(&root(), &project)?;
    let transfer = matches!(action.as_str(), "backup" | "restore" | "restorePreview");
    if transfer {
        ensure!(
            files.len() == 1 && files[0].ends_with(".sonjoo"),
            "Choose one .sonjoo file"
        );
        if action == "backup" {
            directory(&crate::storage::home().join("log-input"))?;
        }
        if action == "restorePreview" {
            return store.preview_backup(&input(&files[0])?);
        }
        ensure!(confirm, "Confirm the transfer");
        options.validate()?;
    }
    match action.as_str() {
        "sample" => {
            use std::io::Write;
            ensure!(
                !store.path.try_exists()?,
                "Project already exists. Choose a new name."
            );
            let mut sample = tempfile::NamedTempFile::new()?;
            for i in 1..=100 {
                let status = match i {
                    1..=5 => 404,
                    6..=8 => 301,
                    9 => 503,
                    _ => 200,
                };
                let minute = i % 60;
                let bytes = 512 * i;
                let micros = 10_000 * i;
                writeln!(
                    sample,
                    r#"{{"time":"2026-03-01T10:{minute:02}:00Z","ip":"192.0.2.1","host":"example.test","agent":"Example","status":{status},"bytes":{bytes},"micros":{micros},"target":"/page-{i}"}}"#
                )?;
            }
            store.import(
                &[sample.path().to_owned()],
                &Options::default(),
                &AtomicBool::new(false),
                &|_| {},
            )
        }
        "preferences" => store.preferences(preferences.context("Expected project preferences")?),
        "preview" => store.preview(
            &files
                .iter()
                .map(|name| input(name))
                .collect::<Result<Vec<_>>>()?,
            &options,
            &AtomicBool::new(false),
        ),
        "import" | "dataset" | "backup" | "restore"
            if action == "import" || background || transfer =>
        {
            if action == "import" {
                options.validate()?;
                ensure!((1..=MAX_FILES).contains(&files.len()), "Select 1–256 files");
            }
            let paths = files
                .iter()
                .map(|name| input(name))
                .collect::<Result<Vec<_>>>()?;
            let progress = Arc::new(Mutex::new(Progress::default()));
            let cancel = Arc::new(AtomicBool::new(false));
            let (current, stop) = (progress.clone(), cancel.clone());
            let worker = std::thread::Builder::new()
                .name("log-import".into())
                .spawn(move || {
                    let update = |p: &Progress| *current.lock().unwrap() = p.clone();
                    if action == "backup" {
                        store.backup(&paths[0], &options, &stop)
                    } else if action == "restore" {
                        store.restore(
                            &paths[0],
                            checksum.context("Preview the backup first")?,
                            &options,
                            &stop,
                        )
                    } else if action == "dataset" {
                        store.ingest(dataset, &stop, &update)
                    } else {
                        store.import(&paths, &options, &stop, &update)
                    }
                })?;
            *slot = Some(Job {
                transfer,
                project,
                progress,
                cancel,
                worker,
            });
            Ok(json!({"state":"running"}))
        }
        "dataset" => store.ingest(dataset, &AtomicBool::new(false), &|_| {}),
        "overlap" if confirm => store.overlap(
            source.context("Select a source")?,
            exclude.context("Specify exclude")?,
        ),
        "removeDataset" if confirm => store.remove_dataset(&dataset.name),
        "coverage" => store.coverage(&coverage, &AtomicBool::new(false)),
        "crawlers" => store.crawlers(&query, &AtomicBool::new(false)),
        "status" | "cancel" => store.status(),
        "delete" if confirm => store.delete(),
        _ => bail!("Invalid log action or missing deletion confirmation"),
    }
}
