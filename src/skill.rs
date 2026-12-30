//! Offline installation of the skill bundled with this executable.
use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const NAME: &str = "sonjoo-audit";
const CONTENT: &[u8] = include_bytes!("../plugins/sonjoo/skills/sonjoo-audit/SKILL.md");
const RECEIPT: &str = ".sonjoo-install.json";
const CLI_RANGE: &str = ">=1.6.2, <2.0.0";

#[derive(Subcommand)]
pub enum Command {
    /// Install the bundled skill offline. Existing copies are preserved.
    Install {
        #[command(flatten)]
        options: Options,
        #[arg(long)]
        replace: bool,
    },
    /// Update an unmodified CLI-managed skill to the bundled revision.
    Update {
        #[command(flatten)]
        options: Options,
        #[arg(long,conflicts_with_all=["dir","scope","agent"])]
        all: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Agent {
    Codex,
    ClaudeCode,
    Antigravity,
}

#[derive(Clone, Copy, ValueEnum)]
enum Scope {
    Project,
    User,
}

#[derive(Args, Clone, Copy)]
pub struct Target {
    /// Codex and Antigravity share the project destination.
    #[arg(long)]
    agent: Agent,
    /// Use the current project directory or the current user's home.
    #[arg(long)]
    scope: Scope,
}

impl Target {
    fn root(self) -> Result<PathBuf> {
        match self.scope {
            Scope::Project => Ok(std::env::current_dir()?),
            Scope::User => std::env::home_dir().context("Cannot locate your home directory"),
        }
    }

    fn path(self, root: &Path) -> PathBuf {
        root.join(match (self.agent, self.scope) {
            (Agent::ClaudeCode, _) => ".claude/skills",
            (Agent::Antigravity, Scope::User) => ".gemini/config/skills",
            _ => ".agents/skills",
        })
        .join(NAME)
    }

    fn command(self, action: &str) -> String {
        let agent = self.agent.to_possible_value().unwrap();
        let scope = self.scope.to_possible_value().unwrap();
        format!(
            "sonjoo skill {action} --agent {} --scope {}",
            agent.get_name(),
            scope.get_name()
        )
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    revision: String,
    cli: semver::VersionReq,
    sha256: String,
}

impl Receipt {
    fn new(content: &[u8], cli: semver::VersionReq) -> Self {
        let revision = hex::encode(Sha256::digest(content));
        let sha256 = hex::encode(Sha256::digest(format!("{revision}\n{cli}")));
        Self {
            revision,
            cli,
            sha256,
        }
    }
}

enum CopyState {
    Missing,
    External,
    Edited(Receipt),
    Managed(Receipt),
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        !meta.is_symlink(),
        "Refusing symbolic link {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Refusing reparse point {}",
            path.display()
        );
    }
    Ok(Some(meta))
}

fn read_file(path: &Path, max: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let meta = metadata(path)?.context("Missing skill file")?;
    ensure!(
        meta.is_file() && meta.len() <= max,
        "Unexpected skill file {}",
        path.display()
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max, "Skill file too large");
    Ok(bytes)
}

fn inspect(root: &Path, path: &Path) -> Result<CopyState> {
    ensure!(root.is_absolute(), "Expected an absolute installation root");
    ensure!(
        metadata(root)?.is_some_and(|m| m.is_dir()),
        "Missing installation root {}",
        root.display()
    );
    let mut dir = root.to_path_buf();
    for component in path.strip_prefix(root)? {
        dir.push(component);
        let Some(meta) = metadata(&dir)? else {
            return Ok(CopyState::Missing);
        };
        ensure!(meta.is_dir(), "Expected a directory at {}", dir.display());
    }
    let file = path.join(RECEIPT);
    if metadata(&file)?.is_none() {
        return Ok(CopyState::External);
    }
    let receipt: Receipt = serde_json::from_slice(&read_file(&file, 4096)?)
        .context("Malformed installation metadata")?;
    ensure!(
        receipt.revision.len() == 64 && receipt.revision.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid revision in installation metadata"
    );
    let content = read_file(&path.join("SKILL.md"), 1024 * 1024)?;
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name();
        if name != "SKILL.md" && name != RECEIPT {
            return Ok(CopyState::Edited(receipt));
        }
    }
    if receipt != Receipt::new(&content, receipt.cli.clone()) {
        return Ok(CopyState::Edited(receipt));
    }
    Ok(CopyState::Managed(receipt))
}

#[derive(Args)]
pub struct Options {
    #[arg(long, requires = "scope")]
    agent: Option<Agent>,
    #[arg(long, requires = "agent")]
    scope: Option<Scope>,
    /// Absolute parent directory for the bundled sonjoo-audit skill.
    #[arg(long,conflicts_with_all=["agent","scope"])]
    dir: Option<PathBuf>,
    #[arg(long)]
    json: bool,
}
fn registry() -> PathBuf {
    sonjoo::storage::home().join("skill-destinations.json")
}
fn custom_dirs() -> Result<Vec<PathBuf>> {
    let path = registry();
    if metadata(&path)?.is_none() {
        return Ok(vec![]);
    }
    Ok(serde_json::from_slice(&read_file(&path, 1024 * 1024)?)?)
}
fn remember(dir: &Path) -> Result<()> {
    let mut dirs = custom_dirs()?;
    if dirs.iter().any(|d| d == dir) {
        return Ok(());
    }
    dirs.push(dir.into());
    let path = registry();
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut temp, &dirs)?;
    temp.persist(path)?;
    Ok(())
}
fn custom_root(dir: &Path) -> Result<PathBuf> {
    ensure!(
        dir.is_absolute()
            && dir.file_name().is_some()
            && !dir
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir)),
        "Use an absolute skills directory without parent traversal"
    );
    Ok(dir.ancestors().last().unwrap().into())
}
impl Command {
    pub fn run(self) -> Result<u8> {
        let (opts, update, all, force) = match self {
            Self::Install { options, replace } => (options, false, false, replace),
            Self::Update { options, all } => (options, true, all, false),
        };
        let mut paths = std::collections::BTreeMap::new();
        if all {
            for scope in [Scope::User, Scope::Project] {
                for agent in [Agent::Codex, Agent::ClaudeCode, Agent::Antigravity] {
                    let target = Target { agent, scope };
                    let root = target.root()?;
                    paths.insert(target.path(&root), (Ok(root), Some(target)));
                }
            }
            for dir in custom_dirs()? {
                paths.insert(dir.join(NAME), (custom_root(&dir), None));
            }
        } else if let Some(dir) = &opts.dir {
            paths.insert(dir.join(NAME), (custom_root(dir), None));
        } else {
            let target = Target {
                agent: opts.agent.context("Choose --agent and --scope, or --dir")?,
                scope: opts.scope.context("Choose a scope")?,
            };
            let root = target.root()?;
            paths.insert(target.path(&root), (Ok(root), Some(target)));
        }
        let mut results = Vec::new();
        let mut failed = false;
        for (path, (root, target)) in paths {
            let mut backup = None;
            let action = (|| -> Result<&str> {
                let root = root?;
                let state = inspect(&root, &path)?;
                if all && !matches!(state, CopyState::Managed(_)) {
                    return Ok("Skipped unmanaged, missing or edited destination");
                }
                if force && !matches!(state, CopyState::Missing) {
                    let saved = tempfile::Builder::new()
                        .prefix(".sonjoo-backup-")
                        .tempdir_in(path.parent().unwrap())?;
                    let previous = saved.path().join(NAME);
                    fs::rename(&path, &previous)?;
                    let _ = saved.keep();
                    backup = Some(previous.clone());
                    if let Err(error) = install_at(target, &root, &path, false) {
                        if let Err(restore) = fs::rename(&previous, &path) {
                            bail!(
                                "{error}. Restore {} manually ({restore})",
                                previous.display()
                            )
                        }
                        backup = None;
                        fs::remove_dir(previous.parent().unwrap())?;
                        return Err(error);
                    }
                    if let Some(dir) = &opts.dir {
                        remember(dir)?
                    }
                    return Ok("Replaced");
                }
                let result = install_at(target, &root, &path, update)?;
                if let Some(dir) = &opts.dir {
                    remember(dir)?
                }
                Ok(result)
            })();
            let (outcome, error) = match action {
                Ok(status) => (status, None),
                Err(e) => {
                    failed = true;
                    ("Failed", Some(format!("{e:#}")))
                }
            };
            if !opts.json {
                if let Some(error) = &error {
                    eprintln!("{} — {error}", path.display());
                } else {
                    println!("{outcome} {NAME} at {}", path.display());
                }
                if let Some(old) = &backup {
                    println!("Backup: {}", old.display());
                }
            }
            results.push(serde_json::json!({"destination":path,"revision":(error.is_none() && !outcome.starts_with("Skipped")).then(||hex::encode(Sha256::digest(CONTENT))),"outcome":outcome,"error":error,"backup":backup}));
        }
        if opts.json {
            println!("{}", serde_json::Value::Array(results));
        }
        Ok(if failed { 2 } else { 0 })
    }
}

#[cfg(test)]
fn install(target: Target, root: &Path, update: bool) -> Result<&'static str> {
    install_at(Some(target), root, &target.path(root), update)
}
fn install_at(
    target: Option<Target>,
    root: &Path,
    path: &Path,
    update: bool,
) -> Result<&'static str> {
    let command = |action: &str| {
        target.map(|t| t.command(action)).unwrap_or_else(|| {
            format!(
                "sonjoo skill {action} --dir {}",
                path.parent().unwrap().display()
            )
        })
    };
    let bundled = Receipt::new(CONTENT, CLI_RANGE.parse()?);
    let previous = match inspect(root, path)? {
        CopyState::Missing if update => bail!("Skill missing. Run {}", command("install")),
        CopyState::Missing => None,
        CopyState::External => {
            bail!("Externally managed copy. Use its original installer or move it aside first.")
        }
        CopyState::Edited(r) => {
            bail!(
                "Local changes detected for revision {}. Back up or move this copy before reinstalling.",
                r.revision
            )
        }
        CopyState::Managed(r) if r == bundled => return Ok("Already current"),
        CopyState::Managed(_) if !update => {
            bail!("Already installed. Run {}", command("update"))
        }
        CopyState::Managed(r) => Some(r),
    };
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".sonjoo-")
        .tempdir_in(parent)?;
    let new = stage.path().join("new");
    fs::create_dir(&new)?;
    fs::write(new.join("SKILL.md"), CONTENT)?;
    fs::write(new.join(RECEIPT), serde_json::to_vec_pretty(&bundled)?)?;
    if let Some(previous) = previous {
        replace(path, stage, previous)?;
        Ok("Updated")
    } else {
        fs::rename(new, path)?;
        Ok("Installed")
    }
}

// Stage both files on the destination filesystem. Preserve the backup if a
// concurrent change also prevents rollback.
fn replace(path: &Path, stage: tempfile::TempDir, expected: Receipt) -> Result<()> {
    let previous = stage.path().join("previous");
    fs::rename(path, &previous)?;
    let publish = || -> Result<()> {
        ensure!(
            matches!(inspect(stage.path(), &previous)?, CopyState::Managed(r) if r == expected),
            "Skill changed during update"
        );
        fs::rename(stage.path().join("new"), path)?;
        Ok(())
    };
    if let Err(error) = publish() {
        if let Err(restore) = fs::rename(&previous, path) {
            let _ = stage.keep();
            bail!(
                "Update failed ({error}). Restore {} manually ({restore}).",
                previous.display()
            );
        }
        return Err(error);
    }
    Ok(())
}

fn describe(target: Target, state: &CopyState, cli: &semver::Version) -> String {
    match state {
        CopyState::Missing => format!(
            "Missing (optional). Install with {}", target.command("install")
        ),
        CopyState::External => "Unknown compatibility. Missing CLI metadata. Check the original installer or plugin manager.".into(),
        CopyState::Edited(r) => format!(
            "Unknown compatibility. Local changes to revision {} (declared CLI {}). Back up and review the changes before reinstalling.",
            &r.revision[..12], r.cli
        ),
        CopyState::Managed(r) => {
            let revision = &r.revision[..12];
            let range = &r.cli;
            if range.matches(cli) {
                format!("Compatible · revision {revision} · CLI {range}")
            } else {
                format!(
                    "Incompatible · revision {revision} · CLI {range}. Run {}",
                    target.command("update")
                )
            }
        }
    }
}

pub fn diagnostics(project: &Path, home: Option<&Path>) -> Vec<String> {
    let cli = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version");
    diagnostics_for(project, home, &cli)
}

pub fn diagnostics_for(project: &Path, home: Option<&Path>, cli: &semver::Version) -> Vec<String> {
    let mut lines = Vec::new();
    match custom_dirs() {
        Ok(dirs) => {
            for dir in dirs {
                let path = dir.join(NAME);
                let state = match custom_root(&dir).and_then(|root| inspect(&root, &path)) {
                    Ok(CopyState::Managed(receipt)) if receipt.cli.matches(cli) => "managed",
                    Ok(CopyState::Managed(_)) => "incompatible",
                    Ok(CopyState::Edited(_)) => "edited",
                    Ok(CopyState::External) => "external",
                    Ok(CopyState::Missing) => "missing",
                    Err(_) => "unsafe or unreadable",
                };
                lines.push(format!("Custom skill {} — {state}", path.display()));
            }
        }
        Err(error) => lines.push(format!("Cannot read skill destinations: {error}")),
    }
    if home.is_none() {
        lines.push("Unknown user skill location. Check your home directory setting.".to_owned());
    }
    for (agent, label) in [
        (Agent::Codex, "Codex"),
        (Agent::ClaudeCode, "Claude Code"),
        (Agent::Antigravity, "Google Antigravity"),
    ] {
        let local = Target {
            agent,
            scope: Scope::Project,
        };
        let mut installed = Vec::new();
        for (root, target, scope) in [
            (Some(project), local, "project"),
            (
                home,
                Target {
                    agent,
                    scope: Scope::User,
                },
                "user",
            ),
        ] {
            let Some(root) = root else { continue };
            let path = target.path(root);
            let description = match inspect(root, &path) {
                Ok(CopyState::Missing) => continue,
                Ok(state) => describe(target, &state, cli),
                Err(e) => format!(
                    "Unknown compatibility. {e:#}. Check permissions and installation metadata before reinstalling."
                ),
            };
            lines.push(format!(
                "{label} ({scope}) · {} · {description}",
                path.display()
            ));
            installed.push(path);
        }
        if installed.is_empty() && home.is_some() {
            lines.push(format!(
                "{label} · {}",
                describe(local, &CopyState::Missing, cli)
            ));
        } else if installed.len() == 2 && installed[0] != installed[1] {
            lines.push(format!("{label} has project and user copies. They may conflict. Check the active skill path in your client before updating."));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    const PROJECT: Target = Target {
        agent: Agent::Codex,
        scope: Scope::Project,
    };

    #[test]
    fn bundle_matches_the_whole_official_directory() -> Result<()> {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/sonjoo/skills/sonjoo-audit");
        assert_eq!(
            fs::read_dir(&source)?.count(),
            1,
            "Include every new skill asset in the CLI bundle"
        );
        assert_eq!(fs::read(source.join("SKILL.md"))?, CONTENT);
        Ok(())
    }

    #[test]
    fn install_repeat_and_upgrade_only_the_selected_copy() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let path = PROJECT.path(root);
        assert!(
            install(PROJECT, root, true)
                .unwrap_err()
                .to_string()
                .contains("skill install --agent codex --scope project")
        );
        assert!(!path.exists());
        let other = Target {
            agent: Agent::ClaudeCode,
            ..PROJECT
        };
        install(other, root, false)?;
        fs::write(other.path(root).join("SKILL.md"), "separate")?;
        assert_eq!(install(PROJECT, root, false)?, "Installed");
        let file = path.join("SKILL.md");
        let time = fs::metadata(&file)?.modified()?;
        for update in [false, true] {
            assert_eq!(install(PROJECT, root, update)?, "Already current");
            assert_eq!(fs::metadata(&file)?.modified()?, time);
        }
        let old = Receipt::new(b"older", "^1.0".parse()?);
        fs::write(&file, b"older")?;
        fs::write(path.join(RECEIPT), serde_json::to_vec(&old)?)?;
        // Simulate failure after staging, when the new directory is missing.
        let empty = tempfile::tempdir_in(root)?;
        assert!(replace(&path, empty, old).is_err());
        assert_eq!(fs::read(&file)?, b"older");
        assert_eq!(install(PROJECT, root, true)?, "Updated");
        assert_eq!(fs::read(file)?, CONTENT);
        assert_eq!(fs::read(other.path(root).join("SKILL.md"))?, b"separate");
        Ok(())
    }

    #[test]
    fn refuse_manual_edits_extra_files_and_external_installations() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        let path = PROJECT.path(root);
        install(PROJECT, root, false)?;
        fs::write(path.join("notes"), "local")?;
        assert!(install(PROJECT, root, true).is_err());
        fs::remove_file(path.join("notes"))?;
        fs::write(path.join("SKILL.md"), "local")?;
        for update in [true, false] {
            assert!(install(PROJECT, root, update).is_err());
        }
        fs::remove_file(path.join(RECEIPT))?;
        for update in [true, false] {
            assert!(install(PROJECT, root, update).is_err());
        }
        assert_eq!(fs::read(path.join("SKILL.md"))?, b"local");
        Ok(())
    }

    #[test]
    fn compatibility_uses_the_declared_interval() -> Result<()> {
        let copy = CopyState::Managed(Receipt::new(b"other revision", ">=1.2.3, <2.0.0".parse()?));
        for (version, compatible) in [
            ("1.2.2", false),
            ("1.2.3", true),
            ("1.99.0", true),
            ("2.0.0", false),
        ] {
            let line = describe(PROJECT, &copy, &version.parse()?);
            assert_eq!(line.starts_with("Compatible"), compatible);
            assert_eq!(
                line.contains("skill update --agent codex --scope project"),
                !compatible
            );
        }
        Ok(())
    }

    #[test]
    fn doctor_reports_both_scopes_and_preserves_unknown_copies() -> Result<()> {
        let project = tempfile::tempdir()?;
        let home = tempfile::tempdir()?;
        let check = || diagnostics(project.path(), Some(home.path())).join("\n");
        assert_eq!(check().matches("Missing (optional)").count(), 3);
        assert_eq!(fs::read_dir(project.path())?.count(), 0);
        let user = Target {
            scope: Scope::User,
            ..PROJECT
        };
        install(PROJECT, project.path(), false)?;
        install(user, home.path(), false)?;
        let file = user.path(home.path()).join(RECEIPT);
        let old = Receipt::new(CONTENT, "<1.0".parse()?);
        fs::write(&file, serde_json::to_vec(&old)?)?;
        let lines = check();
        for expected in [
            "Codex (project)",
            "Codex (user)",
            "Compatible · revision",
            "Incompatible · revision",
            "CLI <1.0",
            "skill update --agent codex --scope user",
            "may conflict",
        ] {
            assert!(lines.contains(expected), "{lines}");
        }
        fs::write(user.path(home.path()).join("SKILL.md"), b"local")?;
        assert!(check().contains("Local changes"));
        fs::write(&file, b"broken")?;
        assert!(check().contains("Malformed installation metadata"));
        assert_eq!(fs::read(&file)?, b"broken");
        fs::remove_file(&file)?;
        assert!(check().contains("Missing CLI metadata"));
        fs::create_dir(&file)?;
        assert!(check().contains("Unexpected skill file"));
        assert_eq!(fs::read(user.path(home.path()).join("SKILL.md"))?, b"local");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn reject_redirected_directory_and_files() -> Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let dir = root.path().join(".agents");
        symlink(outside.path(), &dir)?;
        assert!(install(PROJECT, root.path(), false).is_err());
        assert_eq!(fs::read_dir(outside.path())?.count(), 0);
        fs::remove_file(dir)?;
        install(PROJECT, root.path(), false)?;
        let file = PROJECT.path(root.path()).join("SKILL.md");
        fs::remove_file(&file)?;
        symlink(outside.path(), file)?;
        assert!(install(PROJECT, root.path(), true).is_err());
        Ok(())
    }
}
