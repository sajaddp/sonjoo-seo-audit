use anyhow::{Result, ensure};
use serde_json::{Value, json};
use sonjoo::storage::Store;
use std::{
    fs,
    process::{Command, Stdio},
    time::Duration,
};

struct DesktopHome(tempfile::TempDir);

impl DesktopHome {
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sonjoo"));
        command
            .current_dir(self.0.path())
            .env("SONJOO_HOME", self.0.path())
            .env("BROWSER", "none");
        command
    }
}

impl Drop for DesktopHome {
    fn drop(&mut self) {
        let _ = self.command().args(["desktop", "stop"]).output();
    }
}

#[test]
fn history_uses_system_time_for_display_and_utc_for_json() -> Result<()> {
    let home = DesktopHome(tempfile::tempdir()?);
    let store = Store::at(home.0.path().join("audits.db"))?;
    let stamp = "2026-12-31T23:45:00.000Z";
    store.save(
        &json!({"url":"https://example.com/","timestamp":stamp,"overallScore":95,"categoryResults":[]}),
        "cli",
    )?;

    // Override TZ only in child processes. POSIX zone strings need no host tzdata.
    for (tz, expected) in [
        ("UTC0", "12/31/2026, 11:45:00 PM"),
        ("IST-3:30", "1/1/2027, 3:15:00 AM"),
    ] {
        let mut command = home.command();
        command
            .env("TZ", tz)
            .args(["report", "--list", "--since", stamp]);
        let table = command.output()?;
        ensure!(table.status.success(), "{table:?}");
        assert!(String::from_utf8(table.stdout)?.contains(expected), "{tz}");
        let output = command.args(["--format", "json"]).output()?;
        ensure!(output.status.success(), "{output:?}");
        let rows: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(rows[0]["startedAt"], stamp, "{tz}");
    }
    Ok(())
}

#[test]
fn desktop_reuses_a_running_dashboard_and_shares_cli_history() -> Result<()> {
    let home = DesktopHome(
        tempfile::Builder::new()
            .prefix("sonjoo desktop ")
            .tempdir()?,
    );
    let store = Store::at(home.0.path().join("audits.db"))?;
    let audit_id = store.save(
        &json!({"url":"https://example.com/","overallScore":95,"crawledPages":1,"categoryResults":[]}),
        "cli",
    )?;
    let history = home
        .command()
        .args(["report", "--list", "--format", "json"])
        .output()?;
    ensure!(history.status.success(), "{:?}", history);
    let cli_history: Value = serde_json::from_slice(&history.stdout)?;
    assert_eq!(cli_history[0]["auditId"], audit_id);

    let mut first = home.command();
    // A portable launch must also work without a system CA bundle.
    #[cfg(target_os = "linux")]
    first
        .env("SSL_CERT_DIR", home.0.path())
        .env("SSL_CERT_FILE", "/dev/null");
    let first = first
        .args(["desktop"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let second = home.command().args(["desktop", "open"]).output();
    let first = first.wait_with_output()?;
    let second = second?;
    ensure!(first.status.success(), "{:?}", first);
    ensure!(second.status.success(), "{:?}", second);
    assert_eq!(first.stdout, second.stdout);

    let metadata = home.0.path().join("desktop.json");
    let connection: Value = serde_json::from_slice(&fs::read(&metadata)?)?;
    let url = format!("http://127.0.0.1:{}", connection["port"]);
    let token = connection["token"].as_str().unwrap();
    assert!(String::from_utf8(first.stdout)?.contains(&url));

    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()?;
    let dashboard_history: Value = client
        .get(format!("{url}/api/audits"))
        .header("x-sonjoo-token", token)
        .send()?
        .error_for_status()?
        .json()?;
    assert_eq!(dashboard_history[0]["auditId"], audit_id);
    assert_eq!(
        client
            .post(format!("{url}/api/_desktop/stop"))
            .send()?
            .status(),
        401
    );
    let status = home.command().args(["desktop", "status"]).output()?;
    ensure!(status.status.success(), "{:?}", status);
    assert!(String::from_utf8(status.stdout)?.contains(&url));

    let stopped = home.command().args(["desktop", "stop"]).output()?;
    ensure!(stopped.status.success(), "{:?}", stopped);
    assert!(!metadata.exists());
    assert!(client.get(&url).send().is_err());
    assert_eq!(store.list(None, 1, 0)?[0]["auditId"], audit_id);
    Ok(())
}
