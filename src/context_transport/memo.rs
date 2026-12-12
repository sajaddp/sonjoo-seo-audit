//! Only in-flight requests need resident waiters. Completed observations stay
//! available for the full run, even after SQLite evicts the corresponding pages.
use super::{MemoEntry, MemoError};
use anyhow::Result;
use rusqlite::{params, Connection};
use serde::{de::DeserializeOwned, Serialize};
use std::{collections::HashMap, sync::Arc};

type Cached<T> = std::result::Result<Arc<T>, MemoError>;

pub(super) struct MemoIndex<T> {
    pub(super) pending: HashMap<String, Arc<MemoEntry<T>>>,
    db: Option<Connection>,
    budget: crate::resource::CacheBudget,
    pages: usize,
}

impl<T> Default for MemoIndex<T> {
    fn default() -> Self {
        Self {
            pending: HashMap::new(),
            db: None,
            budget: Default::default(),
            pages: 0,
        }
    }
}

impl<T: Serialize + DeserializeOwned> MemoIndex<T> {
    pub(super) fn configure(&mut self, ceiling: u64) -> Result<()> {
        self.budget.ceiling = ceiling;
        self.resize()
    }

    fn resize(&mut self) -> Result<()> {
        let pages = self.budget.pages();
        if self.pages != pages {
            if let Some(db) = &self.db {
                db.pragma_update(None, "cache_size", pages)?;
                if pages < self.pages {
                    db.execute_batch("PRAGMA shrink_memory")?;
                }
                self.pages = pages;
            }
        }
        Ok(())
    }

    pub(super) fn lookup(&mut self, key: &str) -> Result<Option<Cached<T>>> {
        self.resize()?;
        let Some(db) = &self.db else { return Ok(None) };
        let mut stmt = db.prepare_cached("SELECT data FROM memo WHERE key=?1")?;
        let mut rows = stmt.query([key])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(row.get_ref(0)?.as_blob()?)?))
    }

    pub(super) fn save(&mut self, key: &str, value: &Cached<T>) -> Result<()> {
        if self.db.is_none() {
            let db = Connection::open("")?;
            db.execute_batch(
                "PRAGMA page_size=4096; PRAGMA mmap_size=0;
                CREATE TABLE memo(key TEXT PRIMARY KEY,data BLOB NOT NULL) WITHOUT ROWID;",
            )?;
            self.db = Some(db);
        }
        self.resize()?;
        self.db
            .as_ref()
            .expect("initialized above")
            .prepare_cached("INSERT INTO memo VALUES (?1,?2)")?
            .execute(params![key, serde_json::to_vec(value)?])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FetchedPage, Fetcher};
    use super::*;
    use url::Url;

    #[test]
    fn shrinking_the_page_cache_preserves_completed_observations_and_typed_failures() -> Result<()>
    {
        let url = Url::parse("https://example.test/")?;
        let fetcher = Fetcher::offline(&url, 1000);
        for id in 0..512 {
            fetcher.memoized_page(id.to_string(), None, || {
                Ok(FetchedPage {
                    url: url.clone(),
                    html: String::new(),
                    bytes: Vec::new(),
                    headers: HashMap::from([(
                        "x-evidence".into(),
                        format!("{id}:{}", "x".repeat(1024)),
                    )]),
                    status: 200,
                    response_time_ms: 0.,
                    redirect_chain: Vec::new(),
                })
            })?;
        }
        let failure = fetcher.memoized_page("failure".into(), None, || {
            Err(super::super::BodyLimitExceeded {
                limit: 77,
                decoded: true,
            }
            .into())
        });
        assert!(failure.is_err());
        for ceiling in [
            crate::resource::MIN_BYTES,
            crate::resource::MAX_BYTES,
            crate::resource::MIN_BYTES,
        ] {
            fetcher.configure_cache(ceiling)?;
            {
                let memo = fetcher.shared.memo.lock().unwrap();
                assert!(memo.pending.is_empty());
                let db = memo.db.as_ref().unwrap();
                if ceiling == crate::resource::MIN_BYTES {
                    assert_eq!(
                        db.query_row("PRAGMA cache_size", [], |row| row.get::<_, usize>(0))?,
                        64
                    );
                }
                db.execute_batch("PRAGMA shrink_memory")?;
            }
            for id in [511, 0, 85, 200] {
                let page =
                    fetcher.memoized_page(id.to_string(), None, || panic!("unexpected refetch"))?;
                assert_eq!(
                    page.headers["x-evidence"],
                    format!("{id}:{}", "x".repeat(1024))
                );
            }
            let error = fetcher
                .memoized_page("failure".into(), None, || panic!("unexpected retry"))
                .unwrap_err();
            assert_eq!(
                super::super::BodyLimitExceeded::from_error(&error)
                    .unwrap()
                    .limit,
                77
            );
        }
        Ok(())
    }

    #[test]
    fn failed_index_writes_invalidate_the_run_and_release_waiters() -> Result<()> {
        let url = Url::parse("https://example.test/")?;
        let fetcher = Fetcher::offline(&url, 1000);
        let _ = fetcher.memoized_page("first".into(), None, || anyhow::bail!("fixture failure"));
        fetcher
            .shared
            .memo
            .lock()
            .unwrap()
            .db
            .as_ref()
            .unwrap()
            .execute_batch("PRAGMA query_only=ON")?;
        let error = fetcher
            .memoized_page("second".into(), None, || anyhow::bail!("another failure"))
            .unwrap_err();
        assert!(error.to_string().contains("staging failed"));
        assert!(fetcher.check_body_staging().is_err());
        assert!(fetcher.shared.memo.lock().unwrap().pending.is_empty());
        Ok(())
    }
}
