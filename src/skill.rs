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
    Install(Target),
    /// Update an unmodified CLI-managed skill to the bundled revision.
    Update(Target),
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
    cli: String,
    sha256: String,
}

impl Receipt {
    fn new(content: &[u8], cli: &str) -> Self {
        let revision = hex::encode(Sha256::digest(content));
        let sha256 = hex::encode(Sha256::digest(format!("{revision}\n{cli}")));
        Self {
            revision,
            cli: cli.to_owned(),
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
    let content = read_file(&path.join("SKILL.md"), 1024 * 1024)?;
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name();
        if name != "SKILL.md" && name != RECEIPT {
            return Ok(CopyState::Edited(receipt));
        }
    }
    if receipt != Receipt::new(&content, &receipt.cli) {
        return Ok(CopyState::Edited(receipt));
    }
    Ok(CopyState::Managed(receipt))
}

impl Command {
    pub fn run(self) -> Result<u8> {
        let (target, update) = match self {
            Self::Install(t) => (t, false),
            Self::Update(t) => (t, true),
        };
        let root = target.root()?;
        let path = target.path(&root);
        let action = install(target, &root, update)
            .map_err(|error| anyhow::anyhow!("{} — {error:#}", path.display()))?;
        println!("{action} {NAME} at {}", path.display());
        Ok(0)
    }
}

fn install(target: Target, root: &Path, update: bool) -> Result<&'static str> {
    let path = target.path(root);
    let bundled = Receipt::new(CONTENT, CLI_RANGE);
    let previous = match inspect(root, &path)? {
        CopyState::Missing if update => bail!("Skill missing. Run {}", target.command("install")),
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
            bail!("Already installed. Run {}", target.command("update"))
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
        replace(&path, stage, previous)?;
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
            matches!(inspect(stage.path(),&previous)?,CopyState::Managed(r) if r == expected),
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
        let old = Receipt::new(b"older", "^1.0");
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
