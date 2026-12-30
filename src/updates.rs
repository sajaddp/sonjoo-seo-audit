//! Only an explicit self update may download or replace the CLI.
#[cfg(unix)]
mod portable;
use anyhow::{Result, ensure};
use jiff::Timestamp;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, IsTerminal, Read, Write},
    path::Path,
    time::Duration,
};

const LATEST: &str = "https://api.github.com/repos/sajaddp/sonjoo-seo-audit/releases/latest";
const CHECK: &str = "Run `sonjoo self update --check` to check GitHub.";
const DAY: i64 = 86_400;
const CACHE: &str = "release-check.json";

#[derive(Serialize, Deserialize)]
struct Release {
    checked: i64,
    stable: Version,
    withdrawn: Vec<Version>,
}

fn recent(time: i64, now: i64) -> bool {
    time > now - DAY && time <= now
}

fn stable_version(version: &Version) -> bool {
    version.pre.is_empty() && version.build.is_empty()
}

impl Release {
    fn fetch(endpoint: &str, now: i64) -> Result<Self> {
        let response = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .user_agent("Sonjoo-Release-Check")
            .build()?
            .get(endpoint)
            .timeout(Duration::from_secs(5))
            .send()?;
        ensure!(response.status() == 200, "release service unavailable");
        let mut bytes = vec![];
        response.take(512 * 1024 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 512 * 1024, "oversized release");
        Self::verify(&serde_json::from_slice(&bytes)?, now)
    }

    fn verify(data: &serde_json::Value, now: i64) -> Result<Self> {
        let tag = data["tag_name"].as_str().unwrap_or_default();
        let stable = Version::parse(tag.strip_prefix('v').unwrap_or_default())?;
        let published: Timestamp = data["published_at"].as_str().unwrap_or_default().parse()?;
        ensure!(
            stable_version(&stable)
                && data
                    .get("body")
                    .is_some_and(|body| body.is_null() || body.is_string())
                && data["draft"] == false
                && data["prerelease"] == false
                && published.as_second() <= now
                && data["html_url"]
                    == format!("{}/releases/tag/{tag}", env!("CARGO_PKG_REPOSITORY"))
                && data["assets"].as_array().is_some_and(|assets| assets
                    .iter()
                    .any(|a| a["name"] == "SHA256SUMS"
                        && a["state"] == "uploaded"
                        && a["size"].as_u64().unwrap_or(0) > 0)),
            "invalid stable release"
        );
        // Only a maintainer's explicit marker counts. Missing tags are not withdrawals.
        let mut withdrawn = vec![];
        for line in data["body"].as_str().unwrap_or_default().lines() {
            if let Some(list) = line.trim().strip_prefix("<!-- sonjoo-withdrawn:") {
                let Some(list) = list.strip_suffix("-->") else {
                    anyhow::bail!("invalid withdrawal list")
                };
                for version in list.split(',') {
                    withdrawn.push(Version::parse(version.trim())?);
                }
            }
        }
        ensure!(!withdrawn.contains(&stable), "withdrawn recommendation");
        Ok(Self {
            checked: now,
            stable,
            withdrawn,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Current,
    UpdateAvailable,
    AheadOfStable,
    Withdrawn,
    Unchecked,
    Stale,
    Unavailable,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Current => "Current",
            Self::UpdateAvailable => "Update available",
            Self::AheadOfStable => "Ahead of stable",
            Self::Withdrawn => "Withdrawn",
            Self::Unchecked => "Not checked",
            Self::Stale => "Last check expired",
            Self::Unavailable => "Could not verify the latest release",
        }
    }

    fn next(self) -> &'static str {
        match self {
            Self::Stale | Self::Unchecked => CHECK,
            Self::Unavailable => "Check your network and try again later.",
            Self::Current => "No action needed.",
            Self::AheadOfStable => "Keep this build or review the stable release before switching.",
            Self::UpdateAvailable | Self::Withdrawn => {
                let exe = env::current_exe().unwrap_or_default();
                #[cfg(unix)]
                if self == Self::UpdateAvailable && portable::target(&exe).is_some() {
                    return "Run `sonjoo self update`.";
                }
                if exe.ends_with("Sonjoo.app/Contents/Helpers/sonjoo") {
                    "Install the latest Sonjoo DMG from GitHub Releases."
                } else if exe.ends_with("Programs/Sonjoo/sonjoo.exe") {
                    "Install the latest Sonjoo MSI from GitHub Releases."
                } else if exe == Path::new("/usr/bin/sonjoo") {
                    "Update Sonjoo with your system package manager."
                } else if exe.ends_with(".cargo/bin/sonjoo")
                    || exe.ends_with(".cargo/bin/sonjoo.exe")
                {
                    "Run `cargo install --locked --path .` from the latest stable source."
                } else {
                    "Check your installation method at https://github.com/sajaddp/sonjoo-seo-audit/releases/latest"
                }
            }
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Cache {
    release: Option<Release>,
    attempted: Option<i64>,
    notified: Option<i64>,
}

impl Cache {
    fn due(&self, now: i64) -> bool {
        self.attempted
            .or_else(|| self.release.as_ref().map(|r| r.checked))
            .is_none_or(|time| time <= now - DAY)
    }

    fn read(home: &Path) -> Self {
        let path = home.join(CACHE);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 64 * 1024) {
            return Self::default();
        }
        fs::File::open(path)
            .ok()
            .and_then(|file| serde_json::from_reader(file.take(64 * 1024)).ok())
            .unwrap_or_default()
    }

    fn write(&self, home: &Path) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(home)?;
        serde_json::to_writer(&mut file, self)?;
        ensure!(
            file.as_file().metadata()?.len() <= 64 * 1024,
            "oversized release cache"
        );
        file.persist(home.join(CACHE))?;
        Ok(())
    }

    fn status(&self, installed: &Version, now: i64) -> Status {
        let Some(release) = &self.release else {
            return Status::Unchecked;
        };
        if !stable_version(&release.stable) || release.withdrawn.contains(&release.stable) {
            return Status::Unavailable;
        }
        if !recent(release.checked, now) {
            return Status::Stale;
        }
        if self.attempted.is_some() {
            return Status::Unavailable;
        }
        if release.withdrawn.contains(installed) {
            return Status::Withdrawn;
        }
        match installed.cmp_precedence(&release.stable) {
            std::cmp::Ordering::Less => Status::UpdateAvailable,
            std::cmp::Ordering::Equal => Status::Current,
            std::cmp::Ordering::Greater => Status::AheadOfStable,
        }
    }
}

fn installed() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version")
}

fn print_status(release: Option<&Release>, status: Status, json: bool, action: &str) {
    let latest = release.map(|r| &r.stable);
    let checked = release
        .and_then(|r| Timestamp::from_second(r.checked).ok())
        .map(|date| date.to_string());
    if json {
        println!(
            "{}",
            serde_json::json!({
                "installedVersion": installed(), "targetVersion": latest, "checkedAt": checked,
                "action": action, "status": status, "nextStep": status.next()
            })
        );
    } else {
        println!("CLI {} · {}", installed(), status.label());
        if let Some(release) = release {
            println!(
                "  Last known stable: {} · Checked: {}",
                release.stable,
                checked.as_deref().unwrap_or("unknown")
            );
        }
        if status != Status::Current {
            println!("  {}", status.next());
        }
    }
}

pub fn doctor() {
    let cache = Cache::read(&sonjoo::storage::home());
    print_status(
        cache.release.as_ref(),
        cache.status(&installed(), Timestamp::now().as_second()),
        false,
        "check",
    );
}

fn lock(home: &Path) -> Result<fs::File> {
    super::prepare_home(home)?;
    let mut options = fs::File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.join("release-check.lock"))?;
    file.try_lock()?;
    Ok(file)
}

fn refresh(home: &Path, endpoint: &str, now: i64, force: bool) -> Result<Cache> {
    let _guard = lock(home)?;
    let mut cache = Cache::read(home);
    if !force && !cache.due(now) {
        return Ok(cache);
    }
    cache.attempted = Some(now);
    cache.write(home)?;
    cache.release = Some(Release::fetch(endpoint, now)?);
    cache.attempted = None;
    cache.write(home)?;
    Ok(cache)
}

pub fn update(check: bool, json: bool) -> u8 {
    let now = Timestamp::now().as_second();
    let Ok(cache) = refresh(&sonjoo::storage::home(), LATEST, now, true) else {
        print_status(None, Status::Unavailable, json, "check");
        return 2;
    };
    let status = cache.status(&installed(), now);
    let available = matches!(status, Status::UpdateAvailable | Status::Withdrawn);
    #[cfg(unix)]
    if !check
        && available
        && let Some(release) = &cache.release
        && release.stable.cmp_precedence(&installed()).is_gt()
        && let Ok(exe) = env::current_exe()
        && let Some(target) = portable::target(&exe)
    {
        let version = &release.stable;
        return report_install(version, portable::install(&exe, version, target), json);
    }
    let action = if check {
        "check"
    } else if available {
        "manual"
    } else {
        "none"
    };
    print_status(cache.release.as_ref(), status, json, action);
    match status {
        Status::Current | Status::AheadOfStable => 0,
        Status::UpdateAvailable | Status::Withdrawn => 1,
        _ => 2,
    }
}

#[cfg(unix)]
fn report_install(version: &Version, result: Result<()>, json: bool) -> u8 {
    if let Err(error) = result {
        if json {
            println!(
                "{}",
                serde_json::json!({
                    "installedVersion": installed(), "targetVersion": version, "action": "update",
                    "status": "update-failed", "nextStep": error.to_string()
                })
            );
        } else {
            eprintln!("Update failed. {error} The installed CLI was not replaced.");
        }
        return 2;
    }
    let skills = match env::current_dir() {
        Ok(dir) => crate::skill::diagnostics_for(&dir, env::home_dir().as_deref(), version),
        Err(_) => vec!["Run sonjoo self doctor from your project to check agent skills.".into()],
    };
    let next =
        "Restart running Sonjoo sessions. Review skill compatibility before updating skills.";
    if json {
        println!(
            "{}",
            serde_json::json!({
                "installedVersion": version, "previousVersion": installed(), "targetVersion": version,
                "action": "update", "status": "updated", "nextStep": next, "skills": skills
            })
        );
    } else {
        println!("Updated Sonjoo {} to {version}. {next}", installed());
        for line in skills {
            println!("  {line}");
        }
    }
    0
}

pub fn enabled(home: &Path) -> bool {
    // Only the user's global preference is trusted, never a project override.
    match fs::read(home.join("settings.json")) {
        Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|settings| {
            settings.is_object() && settings.get("updates").is_none_or(|u| u["enabled"] == true)
        }),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

fn interactive(console: bool, terminal: bool, present: impl Fn(&str) -> bool) -> bool {
    console
        && terminal
        && ![
            "CI",
            "GITHUB_ACTIONS",
            "GITLAB_CI",
            "JENKINS_URL",
            "TF_BUILD",
            "SONJOO_NO_UPDATE_CHECK",
            "NO_UPDATE_NOTIFIER",
            "DO_NOT_TRACK",
        ]
        .into_iter()
        .any(present)
}

fn claim_notice(home: &Path, installed: &Version, now: i64) -> Result<Option<String>> {
    let _guard = lock(home)?;
    let mut cache = Cache::read(home);
    let status = cache.status(installed, now);
    if !matches!(status, Status::UpdateAvailable | Status::Withdrawn)
        || cache.notified.is_some_and(|time| time > now - DAY)
    {
        return Ok(None);
    }
    let Some(release) = &cache.release else {
        return Ok(None);
    };
    cache.notified = Some(now);
    cache.write(home)?;
    Ok(Some(format!(
        "Sonjoo {installed} · {} · Stable {}. {}",
        status.label(),
        release.stable,
        status.next()
    )))
}

// Never join a network worker on the audit path. If it is still busy when
// output finishes, leave the notice for the next interactive command.
pub fn background(console: bool) -> impl FnOnce() {
    let home = sonjoo::storage::home();
    let active = home.is_absolute()
        && interactive(
            console,
            io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal(),
            |key| env::var_os(key).is_some(),
        )
        && enabled(&home);
    if active && Cache::read(&home).due(Timestamp::now().as_second()) {
        let dir = home.clone();
        let _ = std::thread::Builder::new()
            .name("release-check".into())
            .spawn(move || {
                let _ = refresh(&dir, LATEST, Timestamp::now().as_second(), false);
            });
    }
    move || {
        if active
            && let Ok(Some(message)) =
                claim_notice(&home, &installed(), Timestamp::now().as_second())
        {
            let _ = writeln!(io::stderr(), "{message}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{io::BufRead, net::TcpListener, sync::mpsc, thread};

    const NOW: i64 = 1_800_000_000;
    fn metadata() -> serde_json::Value {
        json!({
            "tag_name":"v2.0.0", "published_at":"2026-01-01T00:00:00Z",
            "html_url":"https://github.com/sajaddp/sonjoo-seo-audit/releases/tag/v2.0.0",
            "draft":false,"prerelease":false,
            "body":"Notes\n<!-- sonjoo-withdrawn: 1.7.0, 1.7.1 -->",
            "assets":[{"name":"SHA256SUMS","state":"uploaded","size":100}]
        })
    }

    #[test]
    fn stable_comparison_is_local_and_expires() {
        let mut cache = Cache::default();
        let current = Version::new(2, 0, 0);
        assert_eq!(cache.status(&current, NOW), Status::Unchecked);
        cache.release = Some(Release::verify(&metadata(), NOW).unwrap());
        for (v, status) in [
            ("2.0.0", Status::Current),
            ("2.0.0+build", Status::Current),
            ("1.10.0", Status::UpdateAvailable),
            ("2.0.0-rc.2", Status::UpdateAvailable),
            ("2.1.0-alpha", Status::AheadOfStable),
            ("3.0.0", Status::AheadOfStable),
            ("1.7.1", Status::Withdrawn),
        ] {
            assert_eq!(
                cache.status(&Version::parse(v).unwrap(), NOW + DAY - 1),
                status
            );
        }
        assert_eq!(cache.status(&current, NOW + DAY), Status::Stale);
        assert_eq!(cache.status(&current, NOW - 1), Status::Stale);
        assert!(!cache.due(NOW - 1));
        cache.attempted = Some(NOW + 1);
        assert_eq!(cache.status(&current, NOW + 2), Status::Unavailable);
    }

    #[test]
    fn reject_unpublished_mismatched_and_withdrawn_metadata() {
        for (key, value) in [
            ("draft", json!(true)),
            ("prerelease", json!(true)),
            ("assets", json!([])),
            ("body", json!({})),
            ("html_url", json!("https://example.com/releases/tag/v2.0.0")),
            ("tag_name", json!("v2.1.0")),
            ("published_at", json!("2099-01-01T00:00:00Z")),
            ("body", json!("<!-- sonjoo-withdrawn: 2.0.0 -->")),
            ("body", json!("<!-- sonjoo-withdrawn: ? -->")),
        ] {
            let mut data = metadata();
            data[key] = value;
            assert!(Release::verify(&data, NOW).is_err(), "{key}");
        }
    }

    #[test]
    fn no_background_activity_for_automation_or_opt_out() {
        assert!(interactive(true, true, |_| false));
        assert!(!interactive(true, false, |_| false));
        assert!(!interactive(false, true, |_| false));
        for key in [
            "DO_NOT_TRACK",
            "NO_UPDATE_NOTIFIER",
            "CI",
            "GITHUB_ACTIONS",
            "SONJOO_NO_UPDATE_CHECK",
        ] {
            assert!(!interactive(true, true, |k| k == key));
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(enabled(dir.path()));
        fs::write(
            dir.path().join("settings.json"),
            r#"{"updates":{"enabled":false}}"#,
        )
        .unwrap();
        assert!(!enabled(dir.path()));
    }

    fn serve(listener: TcpListener, body: String, on_request: impl FnOnce()) {
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut client = loop {
            match listener.accept() {
                Ok((client, _)) => break client,
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("No release check received: {e}"),
            }
        };
        client.set_nonblocking(false).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut lines = io::BufReader::new(&client).lines().map(Result::unwrap);
        assert_eq!(lines.next().unwrap(), "GET /latest HTTP/1.1");
        for line in lines.take_while(|line| !line.is_empty()) {
            assert!(
                matches!(
                    line.split(':').next().unwrap().to_lowercase().as_str(),
                    "user-agent" | "host" | "accept" | "accept-encoding"
                ),
                "{line}"
            );
        }
        on_request();
        write!(
            client,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    }

    #[test]
    fn rejected_refresh_preserves_the_last_check_without_claiming_current() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest", listener.local_addr().unwrap());
        Cache {
            release: Some(Release::verify(&metadata(), NOW).unwrap()),
            ..Cache::default()
        }
        .write(home)
        .unwrap();
        let mut invalid = metadata();
        invalid["draft"] = json!(true);
        let server = thread::spawn(move || serve(listener, invalid.to_string(), || {}));
        assert!(refresh(home, &url, NOW + 1, true).is_err());
        server.join().unwrap();
        let cache = Cache::read(home);
        assert_eq!(
            cache.status(&Version::new(2, 0, 0), NOW + 2),
            Status::Unavailable
        );
        assert!(!cache.due(NOW + 2));
        assert_eq!(cache.release.unwrap().checked, NOW);
    }

    #[test]
    fn only_one_request_and_notice_even_while_another_command_finishes() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let old = Version::new(1, 9, 0);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest", listener.local_addr().unwrap());
        let (started, waiting) = mpsc::channel();
        let (complete, resume) = mpsc::channel();
        thread::scope(|s| {
            let server = s.spawn(move || {
                serve(listener, metadata().to_string(), || {
                    started.send(()).unwrap();
                    resume.recv_timeout(Duration::from_secs(5)).unwrap();
                });
            });
            let worker = s.spawn(|| refresh(home, &url, NOW, false));
            waiting.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(refresh(home, &url, NOW, false).is_err());
            assert!(claim_notice(home, &old, NOW).is_err());
            complete.send(()).unwrap();
            server.join().unwrap();
            worker.join().unwrap().unwrap();
        });
        refresh(home, &url, NOW + DAY - 1, false).unwrap();
        let notices = thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| s.spawn(|| claim_notice(home, &old, NOW).ok().flatten()))
                .collect();
            handles
                .into_iter()
                .filter_map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(notices.len(), 1);
        assert!(notices[0].contains("1.9.0") && notices[0].contains("2.0.0"));
        assert!(claim_notice(home, &old, NOW + 1).unwrap().is_none());
        assert!(claim_notice(home, &old, NOW - 1).unwrap().is_none());
        assert!(refresh(home, &url, NOW + DAY, false).is_err());
        assert_eq!(Cache::read(home).status(&old, NOW + DAY), Status::Stale);
        assert!(claim_notice(home, &old, NOW + DAY).unwrap().is_none());
        refresh(home, &url, NOW + DAY + 1, false).unwrap();
    }
}
