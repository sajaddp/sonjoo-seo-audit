//! Only portable archives are self-managed. Installers own their copies.
use anyhow::{Context, Result, ensure};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub(super) fn target(exe: &Path) -> Option<&'static str> {
    let target = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        _ => return None,
    };
    let dir = exe.parent()?;
    (option_env!("SONJOO_RELEASE_TARGET") == Some(target)
        && exe.ends_with("sonjoo")
        && !exe.ends_with("Sonjoo.app/Contents/Helpers/sonjoo")
        && !exe.ends_with(".cargo/bin/sonjoo")
        && exe != Path::new("/usr/bin/sonjoo")
        && dir.join("RUST-DEPENDENCIES.txt").is_file()
        && dir.join("rust-licenses").is_dir())
    .then_some(target)
}

fn download(version: &Version, path: &Path, limit: u64) -> Result<()> {
    let name = path.file_name().unwrap().to_string_lossy();
    let url = format!(
        "{}/releases/download/v{version}/{name}",
        env!("CARGO_PKG_REPOSITORY")
    );
    let response = reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("Sonjoo-CLI-Update")
        .build()?
        .get(url)
        .timeout(Duration::from_secs(120))
        .send()?;
    ensure!(response.status() == 200, "Cannot download {name}.");
    let mut file = fs::File::create_new(path)?;
    let size = io::copy(&mut response.take(limit + 1), &mut file)?;
    ensure!((1..=limit).contains(&size), "Invalid size for {name}.");
    Ok(())
}

fn verify_manifest(version: &Version, sums: &Path) -> Result<()> {
    // Bind GitHub's keyless signature to this repository, workflow and exact release tag.
    let verified = Command::new("gh")
        .args(["attestation", "verify"])
        .arg(sums)
        .args([
            "--hostname",
            "github.com",
            "--repo",
            "sajaddp/sonjoo-seo-audit",
            "--signer-workflow",
            "sajaddp/sonjoo-seo-audit/.github/workflows/release.yml",
            "--source-ref",
            &format!("refs/tags/v{version}"),
            "--deny-self-hosted-runners",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Install a current GitHub CLI (gh) and run gh auth login.")?;
    ensure!(
        verified.success(),
        "Cannot verify the signed release checksums. Check gh auth status and update GitHub CLI, or install manually."
    );
    Ok(())
}

pub(super) fn install(exe: &Path, version: &Version, target: &str) -> Result<()> {
    replace(
        exe,
        version,
        target,
        |path, limit| download(version, path, limit),
        |sums| verify_manifest(version, sums),
    )
}

fn replace(
    exe: &Path,
    version: &Version,
    target: &str,
    fetch: impl Fn(&Path, u64) -> Result<()>,
    verify: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let dir = exe.parent().context("Missing installation directory.")?;
    let original = fs::File::open(exe)?;
    original
        .try_lock()
        .context("Cannot lock the installed CLI.")?;
    let before = original.metadata()?;
    let parent = dir.metadata()?;
    ensure!(
        before.is_file()
            && before.nlink() == 1
            && before.uid() == parent.uid()
            && (before.mode() | parent.mode()) & 0o022 == 0
            && before.mode() & 0o6000 == 0,
        "Update a private, unshared portable installation only."
    );
    let stage = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(dir)
        .context("The installation directory must be writable.")?;
    ensure!(
        stage.path().metadata()?.uid() == before.uid(),
        "Run as the installation owner."
    );
    let sums = stage.path().join("SHA256SUMS");
    fetch(&sums, 64 * 1024).context("Could not download release checksums.")?;
    verify(&sums)?;
    let name = format!("sonjoo-v{version}-{target}.tar.gz");
    let manifest = fs::read_to_string(sums)?;
    let suffix = format!("  {name}");
    let mut hashes = manifest
        .lines()
        .filter_map(|line| line.strip_suffix(&suffix));
    let hash = hashes
        .next()
        .context("Missing platform archive in the signed checksums.")?;
    ensure!(
        hashes.next().is_none() && hash.len() == 64,
        "Invalid release checksums."
    );
    let archive = stage.path().join(&name);
    fetch(&archive, 256 * 1024 * 1024).context("Could not download the CLI archive.")?;
    let mut digest = digest_io::IoWrapper(Sha256::new());
    io::copy(&mut fs::File::open(&archive)?, &mut digest)?;
    ensure!(
        hex::encode(digest.0.finalize()) == hash,
        "CLI archive checksum mismatch."
    );

    // Only the verified executable is staged. No user files or skills are unpacked.
    let extracted = Command::new("/usr/bin/tar")
        .current_dir(stage.path())
        .env_clear()
        .args(["-xzf", &name, "sonjoo"])
        .output()?;
    let new = stage.path().join("sonjoo");
    ensure!(
        extracted.status.success() && new.symlink_metadata()?.is_file(),
        "Cannot extract the CLI."
    );
    let probe = Command::new(&new).arg("--version").output()?;
    ensure!(
        probe.status.success() && probe.stdout == format!("sonjoo {version}\n").as_bytes(),
        "The staged CLI failed its version check."
    );
    fs::File::open(&new)?.sync_all()?;
    let current = exe.symlink_metadata()?;
    ensure!(
        (current.dev(), current.ino()) == (before.dev(), before.ino()),
        "Installation changed during update."
    );
    fs::rename(new, exe).context("Could not replace the installed CLI.")?;
    // The rename is already committed even on filesystems without directory sync.
    let _ = fs::File::open(dir).and_then(|directory| directory.sync_all());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub(path: &Path, version: &str) -> Result<()> {
        fs::write(path, format!("#!/bin/sh\necho sonjoo {version}\n"))?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    #[test]
    fn only_a_verified_working_upgrade_replaces_the_executable() -> Result<()> {
        let home = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let exe = home.path().join("sonjoo");
        stub(&exe, "1.0.0")?;
        let source = tempfile::tempdir()?;
        stub(&source.path().join("sonjoo"), "2.0.0")?;
        let tar = Command::new("/usr/bin/tar")
            .current_dir(source.path())
            .args(["-czf", "-", "sonjoo"])
            .output()?;
        assert!(tar.status.success());
        let hash = hex::encode(Sha256::digest(&tar.stdout));
        let target = "x86_64-unknown-linux-gnu";
        for case in [
            "untrusted",
            "wrong-target",
            "interrupted",
            "corrupt",
            "wrong-version",
            "changed",
            "success",
        ] {
            let version = Version::new(2, 0, u64::from(case == "wrong-version"));
            let platform = if case == "wrong-target" {
                "aarch64-apple-darwin"
            } else {
                target
            };
            let sums = format!("{hash}  sonjoo-v{version}-{platform}.tar.gz\n");
            let result = replace(
                &exe,
                &version,
                target,
                |path, _| {
                    if path.ends_with("SHA256SUMS") {
                        fs::write(path, &sums)?;
                    } else {
                        assert!(!matches!(case, "untrusted" | "wrong-target"));
                        if case == "changed" {
                            // A second installer replaced the file after the first one took its lock.
                            fs::remove_file(&exe)?;
                            stub(&exe, "1.0.0")?;
                        }
                        if matches!(case, "interrupted" | "corrupt") {
                            fs::write(path, &tar.stdout[..10])?;
                            ensure!(case != "interrupted", "connection dropped");
                        } else {
                            fs::write(path, &tar.stdout)?;
                        }
                    }
                    Ok(())
                },
                |path| {
                    assert_eq!(fs::read_to_string(path)?, sums);
                    ensure!(case != "untrusted", "invalid signature");
                    Ok(())
                },
            );
            assert_eq!(result.is_ok(), case == "success", "{case}: {result:?}");
            let actual = Command::new(&exe).arg("--version").output()?;
            assert!(actual.status.success());
            let expected = if case == "success" { "2.0.0" } else { "1.0.0" };
            assert_eq!(actual.stdout, format!("sonjoo {expected}\n").as_bytes());
            assert_eq!(fs::read_dir(home.path())?.count(), 1);
        }
        Ok(())
    }
}
