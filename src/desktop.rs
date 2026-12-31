//! Local dashboard launcher using the same audit database as the CLI.
use crate::storage::{self, Store};
use anyhow::{Context, Result, bail};
use reqwest::{StatusCode, blocking::Client};
use serde::Deserialize;
use serde_json::Value;
use std::{
    fs::{self, File},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) const DESKTOP_CONNECTION_FILE: &str = "desktop.json";
pub(crate) const DESKTOP_STOP_PATH: &str = "/api/_desktop/stop";
const WAIT_LIMIT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Deserialize)]
struct Connection {
    port: u16,
    token: String,
    pid: u32,
}

fn dashboard_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        // Only plain HTTP on 127.0.0.1. Minimal Linux images may have no system CA store.
        .tls_certs_only([])
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(1))
        .build()?)
}

fn live_connection(client: &Client, file: &Path) -> Option<Connection> {
    let connection: Connection = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let response = client
        .get(format!(
            "{}/api/runs/current",
            dashboard_url(connection.port)
        ))
        .header("x-sonjoo-token", &connection.token)
        .send()
        .ok()?
        .error_for_status()
        .ok()?;
    response.json::<Value>().ok()?.get("run")?;
    Some(connection)
}

fn lock(home: &Path) -> Result<File> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(home.join("desktop.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn wait_for_start(child: &mut Child, client: &Client, file: &Path) -> Result<Connection> {
    let deadline = Instant::now() + WAIT_LIMIT;
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            bail!("The dashboard exited during startup ({status}).");
        }
        if let Some(connection) = live_connection(client, file)
            && connection.pid == child.id()
        {
            return Ok(connection);
        }
        thread::sleep(POLL_INTERVAL);
    }
    bail!("The dashboard did not become ready within 10 seconds.")
}

fn start(client: &Client, home: &Path) -> Result<Connection> {
    let log = home.join("desktop.log");
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["desktop", "run"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(File::create(&log)?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .context("Could not start the Sonjoo dashboard")?;
    let connection = wait_for_start(&mut child, client, &home.join(DESKTOP_CONNECTION_FILE));
    if connection.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    connection.with_context(|| format!("Dashboard startup failed. See {}", log.display()))
}

pub fn open() -> Result<()> {
    let client = client()?;
    let home = storage::home();
    Store::open()?;
    let lock = lock(&home)?;
    let connection = match live_connection(&client, &home.join(DESKTOP_CONNECTION_FILE))
        .or_else(|| live_connection(&client, &home.join("serve.json")))
    {
        Some(connection) => connection,
        None => start(&client, &home)?,
    };
    drop(lock);
    println!(
        "Sonjoo dashboard is running at {}",
        dashboard_url(connection.port)
    );
    open_browser(connection.port).map(drop)
}

pub fn status() -> Result<()> {
    let client = client()?;
    let home = storage::home();
    if let Some(connection) = live_connection(&client, &home.join(DESKTOP_CONNECTION_FILE)) {
        println!(
            "Sonjoo desktop is running at {}",
            dashboard_url(connection.port)
        );
    } else if let Some(connection) = live_connection(&client, &home.join("serve.json")) {
        println!(
            "Sonjoo serve is running at {}",
            dashboard_url(connection.port)
        );
    } else {
        println!("Sonjoo dashboard is stopped.");
    }
    Ok(())
}

pub fn stop() -> Result<()> {
    let home = storage::home();
    if !home.is_dir() {
        println!("Sonjoo dashboard is stopped.");
        return Ok(());
    }
    let _lock = lock(&home)?;
    let client = client()?;
    let file = home.join(DESKTOP_CONNECTION_FILE);
    if let Some(connection) = live_connection(&client, &file) {
        let response = client
            .post(format!(
                "{}{DESKTOP_STOP_PATH}",
                dashboard_url(connection.port)
            ))
            .header("x-sonjoo-token", &connection.token)
            .send()
            .context("Could not request dashboard shutdown")?;
        if response.status() != StatusCode::NO_CONTENT {
            bail!("The dashboard rejected shutdown ({}).", response.status());
        }
    } else {
        if live_connection(&client, &home.join("serve.json")).is_some() {
            println!("Stop Sonjoo serve from the terminal that started it.");
        } else {
            println!("Sonjoo dashboard is stopped.");
        }
        return Ok(());
    }
    let deadline = Instant::now() + WAIT_LIMIT;
    while file.exists() && Instant::now() < deadline {
        thread::sleep(POLL_INTERVAL);
    }
    if file.exists() {
        bail!(
            "The desktop dashboard did not confirm shutdown. Use sonjoo desktop status to check it."
        );
    }
    println!("Sonjoo desktop stopped.");
    Ok(())
}

pub(crate) fn open_browser(port: u16) -> Result<Option<Child>> {
    if std::env::var("BROWSER").as_deref() == Ok("none") {
        return Ok(None);
    }
    let url = dashboard_url(port);
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    bail!("Open the dashboard in a browser at {url}.");
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    {
        command
            .arg(&url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Some)
            .with_context(|| format!("Could not open the browser at {url}"))
    }
}
