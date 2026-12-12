//! Fallible scratch storage for the synchronous finding producers. Any error
//! invalidates the graph and is propagated before the engine accepts the rows.
use anyhow::{anyhow, Result};
use rusqlite::Connection;
use std::sync::Mutex;

pub(super) struct GraphStore(Mutex<Result<Connection>>);

impl GraphStore {
    pub(super) fn build(fill: impl FnOnce(&Connection) -> Result<()>) -> Self {
        let build = || -> Result<Connection> {
            let db = Connection::open("")?;
            db.execute_batch(
                "PRAGMA cache_size=-2048; PRAGMA temp_store=FILE; PRAGMA mmap_size=0; BEGIN;",
            )?;
            fill(&db)?;
            db.execute_batch("COMMIT")?;
            Ok(db)
        };
        Self(Mutex::new(build()))
    }
    pub(super) fn read<T: Default>(&self, query: impl FnOnce(&Connection) -> Result<T>) -> T {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Ok(db) = state.as_ref() {
            match query(db) {
                Ok(value) => return value,
                Err(error) => *state = Err(error),
            }
        }
        T::default()
    }
    pub(crate) fn check(&self) -> Result<()> {
        let state = self.0.lock().map_err(|_| anyhow!("Graph lock failed"))?;
        state
            .as_ref()
            .map(|_| ())
            .map_err(|e| anyhow!("Graph staging failed: {e:#}"))
    }
}
