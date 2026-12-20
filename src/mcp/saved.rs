//! Only saved runs cross stdio sessions. The OS releases ownership even on
//! abrupt process exit. Status reads never launch work or change the journal.
use super::*;
use anyhow::{Context, ensure};
use rusqlite::{Connection, params};
use std::fs::{File, TryLockError};

pub(super) struct Saved {
    _owner: File,
    db: Mutex<Connection>,
}

fn path(store: &Store, id: &str) -> Result<PathBuf> {
    ensure!(crate::crawl_store::valid_id(id), "Invalid saved run ID");
    Ok(store.path.with_added_extension(format!("{id}.lock")))
}

fn snapshot(db: &Connection, id: &str) -> Result<Option<Run>> {
    let bytes: Option<Vec<u8>> = db
        .query_row("SELECT snapshot FROM mcp_runs WHERE run_id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(bytes.map(|b| serde_json::from_slice(&b)).transpose()?)
}

pub(super) fn lookup(store: &Store, id: &str) -> Result<Option<Run>> {
    let db = Connection::open_with_flags(&store.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let Some(run) = snapshot(&db, id)? else {
        return Ok(None);
    };
    if run.state["status"] != "running" {
        return Ok(Some(run));
    }
    let file = match File::options()
        .read(true)
        .write(true)
        .open(path(store, id)?)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return snapshot(&db, id),
        Err(e) => return Err(e.into()),
    };
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => return Ok(Some(run)),
        Err(e) => return Err(e.into()),
        Ok(()) => {}
    }
    // Publication may have committed between the first read and the lock.
    let mut latest = snapshot(&db, id)?;
    if let Some(run) = &mut latest
        && run.state["status"] == "running"
    {
        run.state["status"] = json!("interrupted");
    }
    Ok(latest)
}

pub(super) struct Resume {
    pub owner: Saved,
    pub args: Value,
    pub request: String,
    pub run: Run,
}

impl Saved {
    pub fn start(store: &Store, run: &Run, args: &Value, request: &str) -> Result<Self> {
        let db = store.connection()?;
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path(store, &run.id)?)?;
        file.try_lock()?;
        db.execute(
            "INSERT INTO mcp_runs(run_id,snapshot,arguments,request) VALUES(?1,?2,?3,?4)",
            params![
                run.id,
                serde_json::to_vec(run)?,
                serde_json::to_vec(args)?,
                request
            ],
        )?;
        Ok(Self {
            _owner: file,
            db: Mutex::new(db),
        })
    }

    pub fn resume(store: &Store, id: &str, input: &Value) -> Result<Resume> {
        ensure!(
            input
                .as_object()
                .unwrap()
                .keys()
                .all(|k| matches!(k.as_str(), "url" | "resumeRunId" | "waitS" | "view")),
            "Resume with the original url and resumeRunId only. Settings are restored automatically."
        );
        let db = store.connection()?;
        let file = File::options()
            .read(true)
            .write(true)
            .open(path(store, id)?)
            .context("No interrupted saved run with this ID. Check audit_status.")?;
        file.try_lock()
            .context("Run already active. Poll audit_status instead.")?;
        let (bytes, request): (Vec<u8>, String) = db
            .query_row(
                "SELECT arguments,request FROM mcp_runs WHERE run_id=?1 AND arguments IS NOT NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .context("Run is no longer resumable.")?;
        let args: Value = serde_json::from_slice(&bytes)?;
        validate_args("audit_url", &args)?;
        let run = snapshot(&db, id)?.context("Saved run unavailable.")?;
        ensure!(
            run.state["status"] == "running"
                && run.id == id
                && run.state["url"] == json!(crate::context::validate_url(string(input, "url"))?),
            "Resume requires the original URL of an interrupted run."
        );
        Ok(Resume {
            owner: Self {
                _owner: file,
                db: Mutex::new(db),
            },
            args,
            request,
            run,
        })
    }

    pub fn progress(&self, run: &Run) -> Result<()> {
        self.db.lock().unwrap().execute(
            "UPDATE mcp_runs SET snapshot=?1 WHERE run_id=?2 AND audit_id IS NULL",
            params![serde_json::to_vec(run)?, run.id],
        )?;
        Ok(())
    }

    // Commit the final status and report together. Drop the request arguments
    // once the run cannot be resumed, and tie its lifetime to the report.
    pub fn finish(db: &Connection, run: &Run) -> Result<()> {
        let changed = db.execute(
            "UPDATE mcp_runs SET snapshot=?1, arguments=NULL, request=NULL, audit_id=?2
             WHERE run_id=?3 AND audit_id IS NULL",
            params![
                serde_json::to_vec(run)?,
                run.state["auditId"].as_str(),
                run.id
            ],
        )?;
        ensure!(changed == 1, "Saved run disappeared before publication");
        Ok(())
    }

    pub fn release(self, store: &Store, run: &Run, request: &str) -> Result<()> {
        if run.failure.is_some() {
            Self::finish(&self.db.lock().unwrap(), run)?;
        }
        drop(self);
        std::fs::remove_file(path(store, &run.id)?)?;
        // This request hash is computed locally and includes the unique run ID.
        // Terminal runs cannot claim these captures again.
        ensure!(
            request.len() == 64 && request.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid audit work key"
        );
        let work = store.path.with_added_extension("audit-work").join(request);
        if work.try_exists()? {
            std::fs::remove_dir_all(work)?;
        }
        Ok(())
    }
}
