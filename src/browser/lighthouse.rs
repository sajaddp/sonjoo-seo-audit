use super::*;
use anyhow::ensure;
use std::io::{BufRead, BufReader};
use std::sync::mpsc;
use url::Url;

pub(crate) fn run(
    page: Option<(&Url, &str, &crate::url_filter::UrlFilter)>,
    cancel: Arc<AtomicBool>,
) -> Result<Value> {
    let root=std::env::var_os("SONJOO_LIGHTHOUSE_ROOT").map(PathBuf::from)
        .filter(|dir|dir.is_absolute() && dir.join("node_modules/lighthouse/package.json").is_file())
        .context("Set SONJOO_LIGHTHOUSE_ROOT to a trusted directory containing Lighthouse and puppeteer-core.")?;
    let executable = discover_executable()?;
    let deadline = Instant::now() + Duration::from_secs(if page.is_some() { 90 } else { 12 });
    let chrome = if page.is_some() {
        Some(
            Chrome::launch(
                &BrowserOptions {
                    executable: Some(executable),
                    ..Default::default()
                },
                &cancel,
                Some(deadline),
            )
            .map_err(|_| anyhow!("Could not launch Chromium for Lighthouse."))?,
        )
    } else {
        None
    };
    let mut command = Command::new("node");
    command.current_dir(root).env_clear();
    for name in [
        "PATH",
        "SystemRoot",
        "HOME",
        "TMPDIR",
        "TEMP",
        "USERPROFILE",
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut child = command
        .args([
            "--max-old-space-size=512",
            "--input-type=module",
            "--eval",
            include_str!("lighthouse.mjs"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Install a compatible Node.js runtime.")?;
    let mut input = child.stdin.take().context("No runner input.")?;
    let output = child.stdout.take().context("No runner output.")?;
    let (send, recv) = mpsc::sync_channel(4);
    let read = thread::spawn(move || {
        for line in BufReader::new(output.take(4 * 1024 * 1024)).lines() {
            let Ok(line) = line else {
                break;
            };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let outcome = (|| {
        let mut missed = 0;
        let fetcher = page.map(|(url, ..)| {
            Fetcher::new(url, 10000)
                .with_network_mode("strict", Vec::new())
                .with_cancel(cancel.clone())
                .restrict_origins(vec![url.origin()])
        });
        let initial = match (&chrome, page) {
            (Some((_, endpoint)), Some((url, device, _))) => {
                json!({"url":url,"device":device,"endpoint":endpoint})
            }
            _ => json!({}),
        };
        writeln!(input, "{initial}")?;
        loop {
            cancelled(&cancel)?;
            ensure!(Instant::now() < deadline, "Lighthouse timed out.");
            let line = match recv.recv_timeout(Duration::from_millis(100)) {
                Ok(l) => l,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!(
                    "Lighthouse unavailable. Check Node.js, Lighthouse, puppeteer-core and Chromium versions."
                ),
            };
            let mut msg: Value = serde_json::from_str(&line)?;
            if msg["runtime"].is_string() {
                msg["unavailableRequests"] = json!(missed);
                return Ok(msg);
            }
            let (Some((target, _, filters)), Some(client)) = (page, &fetcher) else {
                bail!("Unexpected runner request.");
            };
            let url = msg["url"].as_str().unwrap_or_default();
            let allowed = msg["id"].as_u64().is_some_and(|id| id <= 200)
                && validate_url(url).is_ok_and(|u| {
                    u.origin() == target.origin()
                        && u.username().is_empty()
                        && u.password().is_none()
                })
                && (msg["navigation"] != true || filters.should_crawl(url));
            let mut answer = json!({"id":msg["id"]});
            if allowed
                && let Ok(response) = client.request(
                    url,
                    RequestOptions {
                        headers: vec![(
                            "User-Agent".into(),
                            msg["agent"].as_str().unwrap_or(DEFAULT_UA).to_owned(),
                        )],
                        follow_redirects: false,
                        bytes_only: true,
                        memoize: false,
                        retry_rate_limits: false,
                        max_bytes: MAX_BROWSER_RESPONSE_BYTES,
                        abandon_deadline: Some(deadline),
                        ..Default::default()
                    },
                )
            {
                answer["status"] = json!(response.status);
                answer["headers"] = json!(
                    response
                        .headers
                        .into_iter()
                        .filter(|(k, _)| matches!(
                            k.as_str(),
                            "location"
                                | "content-type"
                                | "content-security-policy"
                                | "cache-control"
                                | "access-control-allow-origin"
                                | "x-content-type-options"
                        ))
                        .collect::<HashMap<_, _>>()
                );
                answer["body"] = json!(STANDARD.encode(response.bytes));
            } else {
                missed += 1;
            }
            writeln!(input, "{answer}")?;
        }
    })();
    drop(recv);
    let _ = child.kill();
    let _ = child.wait();
    let _ = read.join();
    outcome
}
