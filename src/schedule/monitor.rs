// A short monitor checks one saved starting address, never its crawl profile.
use super::{Claimed, Store, now};
use crate::context::{Context, Fetcher, RequestOptions, parse_retry_after};
use anyhow::{Context as _, Result, bail, ensure};
use rusqlite::{OptionalExtension, params};
use url::Url;

fn observe(url: &Url, client: Fetcher, retry: &mut i64) -> Result<u8> {
    let mut read = |url: &Url| {
        let page = client
            .request(
                url.as_str(),
                RequestOptions {
                    follow_redirects: false,
                    retry_rate_limits: false,
                    memoize: false,
                    max_bytes: 2 * 1024 * 1024,
                    ..Default::default()
                },
            )
            .ok()
            .context("Request failed or exceeded 2 MiB")?;
        if matches!(page.status, 429 | 503) {
            let delay = parse_retry_after(page.header("retry-after"), now() as u64 * 1000)
                .unwrap_or_default()
                .div_ceil(1000);
            *retry = (delay as i64).max(3600);
            bail!("HTTP {}. Monitoring backed off.", page.status);
        }
        Ok(page)
    };
    let robots = read(&url.join("/robots.txt")?)?;
    let delay = match robots.status {
        404 | 410 => 1.,
        200..=299 => {
            let policy = crate::crawler::RobotsMatcher::new(&robots.html, crate::AUDIT_USER_AGENT);
            ensure!(policy.is_allowed(url.as_str()), "Blocked by robots.txt");
            policy.crawl_delay_seconds.unwrap_or_default().max(1.)
        }
        _ => bail!("Could not verify robots.txt"),
    };
    ensure!(delay <= 30., "Crawl delay exceeds the monitoring window");
    std::thread::sleep(std::time::Duration::from_secs_f64(delay));
    let page = read(url)?;
    ensure!(
        page.status == 200,
        "HTTP {}. No HTML comparison.",
        page.status
    );
    ensure!(
        page.header("content-type").is_some_and(|s| s
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("text/html")),
        "Expected HTML"
    );
    let page = Context::from_page(page, client);
    let noindex = crate::engine::google_directives(&page)
        .iter()
        .any(|d| matches!(d.as_str(), "noindex" | "none"));
    let missing_title = page
        .select("title")
        .iter()
        .all(|node| node.text().all(|s| s.trim().is_empty()));
    Ok(u8::from(noindex) | (u8::from(missing_title) << 1))
}

fn summary(before: Option<u8>, flags: u8) -> String {
    let mut changes = vec![];
    for (mask, label) in [(1, "noindex"), (2, "missing title")] {
        let state = match (before.map(|n| n & mask != 0), flags & mask != 0) {
            (None, true) => "Baseline",
            (Some(false), true) => "New",
            (Some(true), true) => "Persistent",
            (Some(true), false) => "Recovered",
            _ => continue,
        };
        changes.push(format!("{state} · {label}"));
    }
    if changes.is_empty() {
        "No noindex or missing title observed".into()
    } else {
        changes.join(" / ")
    }
}

pub(crate) fn run(store: &Store, claim: &Claimed) -> Result<()> {
    let url = Url::parse(&claim.options.url)?;
    let client = Fetcher::new(&url, 10000)
        .with_network_mode("strict", vec![])
        .restrict_origins(vec![url.origin()]);
    let mut retry = 0;
    let result = observe(&url, client, &mut retry);
    finish(store, claim.id, now(), result, retry)
}

pub(super) fn finish(
    store: &Store,
    id: i64,
    time: i64,
    result: Result<u8>,
    retry: i64,
) -> Result<()> {
    let mut conn = store.connection()?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let schedule: i64 = tx.query_row(
        "SELECT schedule_id FROM crawl_schedule_runs WHERE id=? AND status='running'",
        [id],
        |r| r.get(0),
    )?;
    let (status, error) = match result {
        Ok(flags) => {
            let before = tx.query_row("SELECT o.flags FROM crawl_schedule_runs r JOIN monitor_observations o ON o.run_id=r.id
                WHERE r.schedule_id=? ORDER BY r.due_at DESC LIMIT 1",[schedule],|r| r.get(0)).optional()?;
            tx.execute(
                "INSERT INTO monitor_observations VALUES(?,?,?)",
                params![id, flags, summary(before, flags)],
            )?;
            ("completed", None)
        }
        Err(e) => ("failed", Some(e.to_string())),
    };
    tx.execute(
        "UPDATE crawl_schedule_runs SET status=?,error=?,finished_at=? WHERE id=?",
        params![status, error, time, id],
    )?;
    if let Some((due, period)) = tx
        .query_row(
            "SELECT s.next_at,m.minutes*60 FROM crawl_schedules s
         JOIN schedule_monitors m ON m.schedule_id=s.id WHERE s.id=?",
            [schedule],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .optional()?
    {
        if due <= time {
            super::record_missed(&tx, schedule, due, period, time, time)?;
        }
        if retry > 0 {
            let wait = (time + retry - due).max(0);
            let until = due + (wait + period - 1) / period * period;
            tx.execute(
                "UPDATE schedule_monitors SET retry_at=? WHERE schedule_id=?",
                params![until, schedule],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[test]
fn observes_only_the_requested_page_after_robots() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    for (response, expected) in [
        (
            "200 OK\r\nContent-Type: text/html\r\n\r\n<title>Test</title><meta name=robots content=noindex>",
            Some(1),
        ),
        ("429 Too Many Requests\r\nRetry-After: 7200\r\n\r\n", None),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/watch", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            for (path, body) in [
                ("/robots.txt", "404 Not Found\r\n\r\n"),
                ("/watch", response),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let read = stream.read(&mut buf).unwrap();
                assert!(String::from_utf8_lossy(&buf[..read]).starts_with(&format!("GET {path} ")));
                write!(stream, "HTTP/1.1 {body}").unwrap();
            }
        });
        let mut retry = 0;
        let result = observe(&url, Fetcher::new(&url, 2000), &mut retry);
        assert_eq!(result.ok(), expected);
        assert_eq!(retry, if expected.is_some() { 0 } else { 7200 });
        server.join().unwrap();
    }
}
