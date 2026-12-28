//! An operator-controlled browser owns the entire session, including sign-in and MFA.
use super::*;
use crate::context::FetchedPage;
use anyhow::ensure;
use std::{
    io::{BufRead, BufReader},
    sync::{Mutex, mpsc},
};
use url::Url;

struct Session {
    child: Child,
    replies: mpsc::Receiver<Value>,
}

impl Drop for Session {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) struct Login {
    session: Mutex<Session>,
    pub waiting: AtomicBool,
    pub stopped: AtomicBool,
}

impl Login {
    pub fn start(
        url: &Url,
        marker: &str,
        address: IpAddr,
        timeout: u64,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let root = std::env::var_os("SONJOO_PLAYWRIGHT_ROOT")
            .map(PathBuf::from)
            .filter(|dir| {
                dir.is_absolute() && dir.join("node_modules/playwright/package.json").is_file()
            })
            .context("Set SONJOO_PLAYWRIGHT_ROOT to a trusted directory containing Playwright.")?;
        let executable = discover_executable()?;
        let mut command = Command::new("node");
        command.current_dir(root).env_clear();
        for name in [
            "PATH",
            "SystemRoot",
            "HOME",
            "TMPDIR",
            "TEMP",
            "USERPROFILE",
            "DISPLAY",
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
            "XDG_RUNTIME_DIR",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        let mut child = command
            .args(["--input-type=module", "--eval", include_str!("signin.mjs")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Install Node.js for browser sign-in.")?;
        let output = child.stdout.take().unwrap();
        let (send, replies) = mpsc::sync_channel(2);
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = String::new();
                if reader
                    .by_ref()
                    .take(13 * 1024 * 1024)
                    .read_line(&mut line)
                    .is_err()
                {
                    break;
                }
                let Ok(reply) = serde_json::from_str(&line) else {
                    break;
                };
                if send.send(reply).is_err() {
                    break;
                }
            }
        });
        let mut session = Session { child, replies };
        let waiting = AtomicBool::new(false);
        let init = json!({"url":url,"marker":marker,"address":address,"timeout":timeout,"executable":executable,"headless":false});
        ensure!(
            session.exchange(
                init,
                cancel,
                &waiting,
                Instant::now() + Duration::from_secs(20)
            )?["ready"]
                == true,
            "Browser sign-in unavailable"
        );
        Ok(Self {
            session: Mutex::new(session),
            waiting,
            stopped: AtomicBool::new(false),
        })
    }
    pub fn fetch(
        &self,
        url: Url,
        cancel: &AtomicBool,
        deadline: Option<Instant>,
    ) -> Result<FetchedPage> {
        let mut session = self.session.lock().unwrap();
        let limit = Instant::now() + Duration::from_secs(660);
        let mut reply = session
            .exchange(
                json!({"url":url}),
                cancel,
                &self.waiting,
                deadline.map_or(limit, |end| end.min(limit)),
            )
            .inspect_err(|_| self.stopped.store(true, Ordering::Release))?;
        let status = reply["status"]
            .as_u64()
            .context("Private page unavailable or larger than 2 MiB")? as u16;
        let Value::String(html) = reply["html"].take() else {
            bail!("Missing private page")
        };
        Ok(FetchedPage {
            redirect_chain: vec![json!({"url":url,"statusCode":status})],
            url,
            html,
            status,
            headers: serde_json::from_value(reply["headers"].take())?,
            bytes: vec![],
            response_time_ms: reply["elapsed"].as_f64().unwrap_or_default(),
        })
    }
}
impl Session {
    fn exchange(
        &mut self,
        input: Value,
        cancel: &AtomicBool,
        waiting: &AtomicBool,
        end: Instant,
    ) -> Result<Value> {
        writeln!(self.child.stdin.as_mut().unwrap(), "{input}")?;

        loop {
            cancelled(cancel)?;
            ensure!(Instant::now() < end, "Sign-in timed out");
            match self.replies.recv_timeout(Duration::from_millis(100)) {
                Ok(reply) if reply["waiting"].is_boolean() => {
                    waiting.store(reply["waiting"] == true, Ordering::Release)
                }
                Ok(reply) if reply["stopped"] != true => return Ok(reply),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => bail!("Private session ended. Check browser setup and the signed-in element."),
            }
        }
    }
}
