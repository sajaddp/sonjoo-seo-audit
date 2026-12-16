//! Exact ready-queue scheduling for the crawl coordinator.
use super::{HostState, MAX_BACKOFF_MS, host};
use crate::crawl_store::CrawlJournal;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(serde::Serialize, serde::Deserialize)]
struct Retry {
    url: String,
    attempts: usize,
    until_ms: u64,
    backoffs: usize,
    delay_ms: u64,
    retry_after: Option<u64>,
}

pub(super) struct CrawlQueue<'a> {
    db: &'a Connection,
    first: i64,
    tail: i64,
    host_counts: HashMap<String, usize>,
    depths: Option<BTreeMap<usize, usize>>,
    len: usize,
    visited: usize,
}

impl<'a> CrawlQueue<'a> {
    pub(super) fn new(db: &'a Connection, depth_ordered: bool) -> Result<Self> {
        // Durable rows retain in-flight URLs until their result and discoveries commit.
        // This connection-local table indexes only the ready order of the current run.
        db.execute_batch(
            "CREATE TEMP TABLE crawl_visited (url TEXT PRIMARY KEY) WITHOUT ROWID;
             CREATE TEMP TABLE crawl_ready_frontier (
                 position INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE,
                 host TEXT NOT NULL, depth INTEGER NOT NULL
             );",
        )?;
        let queue = Self {
            db,
            first: 0,
            tail: 0,
            host_counts: HashMap::new(),
            depths: depth_ordered.then(BTreeMap::new),
            len: 0,
            visited: 0,
        };
        db.execute_batch(
            "CREATE INDEX temp.crawl_ready_host ON crawl_ready_frontier(host, position)",
        )?;
        if depth_ordered {
            db.execute_batch(
                "CREATE INDEX temp.crawl_ready_depth ON crawl_ready_frontier(depth, position);
                 CREATE INDEX temp.crawl_ready_host_depth ON crawl_ready_frontier(host, depth, position)",
            )?;
        }
        Ok(queue)
    }

    fn insert(&mut self, url: &str, host: &str, depth: usize, front: bool) -> Result<()> {
        let position = if front {
            self.first = self
                .first
                .checked_sub(1)
                .ok_or_else(|| anyhow::anyhow!("Crawl retry position overflow"))?;
            self.first
        } else {
            let position = self.tail;
            self.tail = self
                .tail
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Crawl queue position overflow"))?;
            position
        };
        self.db.prepare_cached(
            "INSERT INTO temp.crawl_ready_frontier(position,url,host,depth) VALUES (?1,?2,?3,?4)",
        )?.execute(params![position, url, host, depth])?;
        Ok(())
    }

    fn pop<'h>(
        &self,
        hosts: impl Iterator<Item = &'h str>,
        only_one_host: bool,
        depth: Option<usize>,
    ) -> Result<Option<(String, String)>> {
        let read = |row: &rusqlite::Row<'_>| Ok((row.get(0)?, row.get(1)?));
        if only_one_host {
            if let Some(depth) = depth {
                return Ok(self.db.prepare_cached(
                    "DELETE FROM temp.crawl_ready_frontier
                     WHERE position=(SELECT min(position) FROM temp.crawl_ready_frontier WHERE depth=?1)
                     RETURNING url,host",
                )?.query_row([depth], read).optional()?);
            }
            return Ok(self
                .db
                .prepare_cached(
                    "DELETE FROM temp.crawl_ready_frontier
                 WHERE position=(SELECT min(position) FROM temp.crawl_ready_frontier)
                 RETURNING url,host",
                )?
                .query_row([], read)
                .optional()?);
        }
        let mut first = None;
        let mut by_host = self.db.prepare_cached(
            if depth.is_some() {
                "SELECT position FROM temp.crawl_ready_frontier WHERE host=?1 AND depth=?2 ORDER BY position LIMIT 1"
            } else {
                "SELECT position FROM temp.crawl_ready_frontier WHERE host=?1 ORDER BY position LIMIT 1"
            },
        )?;
        for host in hosts {
            let position = if let Some(depth) = depth {
                by_host.query_row(params![host, depth], |row| row.get::<_, i64>(0))
            } else {
                by_host.query_row([host], |row| row.get::<_, i64>(0))
            }
            .optional()?;
            if let Some(position) = position {
                first = Some(first.map_or(position, |earliest: i64| earliest.min(position)));
            }
        }
        let Some(position) = first else {
            return Ok(None);
        };
        Ok(self
            .db
            .prepare_cached(
                "DELETE FROM temp.crawl_ready_frontier WHERE position=?1 RETURNING url,host",
            )?
            .query_row([position], read)
            .optional()?)
    }

    pub(super) fn visit(&self, mut visit: impl FnMut(&str, &str) -> Result<()>) -> Result<()> {
        let mut statement = self
            .db
            .prepare_cached("SELECT url,host FROM temp.crawl_ready_frontier ORDER BY position")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?)?;
        }
        Ok(())
    }

    pub(super) fn mark_visited(&mut self, url: &str) -> Result<bool> {
        let inserted = self
            .db
            .prepare_cached("INSERT OR IGNORE INTO temp.crawl_visited(url) VALUES (?1)")?
            .execute([url])?
            != 0;
        self.visited += usize::from(inserted);
        Ok(inserted)
    }

    pub(super) fn was_visited(&self, url: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached("SELECT 1 FROM temp.crawl_visited WHERE url=?1")?
            .exists([url])?)
    }

    pub(super) fn visited_len(&self) -> usize {
        self.visited
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn next_depth(&self) -> Option<usize> {
        self.depths
            .as_ref()?
            .first_key_value()
            .map(|(&depth, _)| depth)
    }

    pub(super) fn push_back(&mut self, url: &str, depth: usize) -> Result<()> {
        self.push(url, depth, false)
    }

    pub(super) fn push_front(&mut self, url: &str, depth: usize) -> Result<()> {
        self.push(url, depth, true)
    }

    fn push(&mut self, url: &str, depth: usize, front: bool) -> Result<()> {
        let host = host(url);
        self.insert(url, &host, depth, front)?;
        *self.host_counts.entry(host).or_default() += 1;
        if let Some(depths) = &mut self.depths {
            *depths.entry(depth).or_default() += 1;
        }
        self.len += 1;
        Ok(())
    }

    pub(super) fn pop_dispatchable(
        &mut self,
        hosts: &HashMap<String, HostState>,
        limit: usize,
    ) -> Result<Option<(String, String)>> {
        let ready = |host: &str| {
            hosts
                .get(host)
                .is_none_or(|state| state.abandoned || state.active < state.concurrency(limit))
        };
        // A sitemap can load the entire same-host frontier before the first fetch.
        // Wait for a worker event if every host is already at its concurrency limit.
        if !self.host_counts.keys().any(|host| ready(host)) {
            return Ok(None);
        }
        let depth = self.next_depth();
        let pair = self.pop(
            self.host_counts
                .keys()
                .filter(|host| ready(host))
                .map(String::as_str),
            self.host_counts.len() == 1,
            depth,
        )?;
        if let Some((_, host)) = &pair {
            if let std::collections::hash_map::Entry::Occupied(mut count) =
                self.host_counts.entry(host.clone())
            {
                *count.get_mut() -= 1;
                if *count.get() == 0 {
                    count.remove();
                }
            }
            if let (Some(depth), Some(depths)) = (depth, &mut self.depths) {
                let count = depths
                    .get_mut(&depth)
                    .expect("dispatchable depth is tracked");
                *count -= 1;
                if *count == 0 {
                    depths.remove(&depth);
                }
            }
            self.len -= 1;
        }
        Ok(pair)
    }

    pub(super) fn retry(
        &mut self,
        url: &str,
        depth: usize,
        attempt: usize,
        wait: u64,
        state: &HostState,
    ) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.save_retry(&Retry {
            url: url.to_owned(),
            attempts: attempt,
            until_ms: super::epoch_ms()
                .checked_add(wait)
                .ok_or_else(|| anyhow::anyhow!("Retry deadline overflow"))?,
            backoffs: state.consecutive_backoffs,
            delay_ms: state.extra_delay_ms,
            retry_after: state.last_retry_after_s,
        })?;
        Self::save_pacing(&tx, &host(url), state)?;
        tx.commit()?;
        self.push_front(url, depth)
    }

    // Retry rows disappear on completion. Retain the last host-wide pacing
    // values independently, including a success that reset the backoff count.
    fn save_pacing(db: &Connection, key: &str, state: &HostState) -> Result<()> {
        db.prepare_cached(
            "INSERT OR REPLACE INTO crawl_host_pacing(host,backoffs,delay_ms,retry_after)
             VALUES (?1,?2,?3,?4)",
        )?
        .execute(params![
            key,
            state.consecutive_backoffs,
            state.extra_delay_ms,
            state.last_retry_after_s
        ])?;
        Ok(())
    }

    fn save_retry(&self, retry: &Retry) -> Result<()> {
        let mut insert = self.db.prepare_cached(
            "INSERT OR REPLACE INTO crawl_retries(url,attempts,until_ms,backoffs,delay_ms,retry_after)
             VALUES (?1,?2,?3,?4,?5,?6)",
        )?;
        insert.execute(params![
            retry.url,
            retry.attempts,
            retry.until_ms,
            retry.backoffs,
            retry.delay_ms,
            retry.retry_after
        ])?;
        Ok(())
    }

    // The value-returning crawler can resume from its snapshot without a journal.
    pub(super) fn snapshot_retries(
        &self,
        snapshot: &mut Value,
        retained: &mut crate::resource::OwnedDocument,
    ) -> Result<()> {
        let mut statement = self.db.prepare(
            "SELECT url,attempts,until_ms,backoffs,delay_ms,retry_after
             FROM crawl_retries ORDER BY rowid",
        )?;
        let mut rows = statement.query([])?;
        let mut retries = Vec::new();
        while let Some(row) = rows.next()? {
            let retry = Retry {
                url: row.get(0)?,
                attempts: row.get(1)?,
                until_ms: row.get(2)?,
                backoffs: row.get(3)?,
                delay_ms: row.get(4)?,
                retry_after: row.get(5)?,
            };
            serde_json::to_writer(&mut *retained, &retry)?;
            retries.push(serde_json::to_value(retry)?);
        }
        if !retries.is_empty() {
            snapshot["_retries"] = Value::Array(retries);
        }
        Ok(())
    }

    pub(super) fn restore_retries(&mut self, snapshot: &Value, max_wait: u64) -> Result<()> {
        let Some(rows) = snapshot.get("_retries") else {
            return Ok(());
        };
        let retries = rows
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Invalid saved crawl retries"))?;
        // The fallback delay may include up to 20% jitter after capping.
        let max_wait = max_wait.max(MAX_BACKOFF_MS + MAX_BACKOFF_MS / 5);
        for row in retries {
            let retry: Retry = serde_json::from_value(row.clone())?;
            anyhow::ensure!(
                (1..=super::MAX_RATE_LIMIT_RETRIES).contains(&retry.attempts)
                    && retry.until_ms.saturating_sub(super::epoch_ms()) <= max_wait,
                "Invalid saved crawl retry"
            );
            // In-flight work at the deadline can appear after ordinary pending URLs.
            // Reapply push_front in the original retry order without changing counts.
            let position = self
                .first
                .checked_sub(1)
                .ok_or_else(|| anyhow::anyhow!("Crawl retry position overflow"))?;
            if self
                .db
                .prepare_cached("UPDATE temp.crawl_ready_frontier SET position=?1 WHERE url=?2")?
                .execute(params![position, retry.url])?
                != 0
            {
                self.first = position;
                self.save_retry(&retry)?;
            }
        }
        Ok(())
    }

    pub(super) fn next_attempt(&self, url: &str) -> Result<usize> {
        let previous = self
            .db
            .prepare_cached("SELECT attempts FROM crawl_retries WHERE url=?1")?
            .query_row([url], |row| row.get::<_, usize>(0))
            .optional()?
            .unwrap_or_default();
        anyhow::ensure!(
            previous <= super::MAX_RATE_LIMIT_RETRIES,
            "Invalid saved retry count"
        );
        Ok(previous + 1)
    }

    pub(super) fn finish_retry(&self, url: &str) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM crawl_retries WHERE url=?1")?
            .execute([url])?;
        Ok(())
    }

    pub(super) fn restore_backoff(
        &self,
        hosts: &mut HashMap<String, HostState>,
        order: &mut Vec<String>,
        pacing: &mut super::Pacing,
    ) -> Result<()> {
        fn restore(state: &mut HostState, row: &rusqlite::Row<'_>, start: usize) -> Result<()> {
            state.consecutive_backoffs = row.get(start)?;
            state.extra_delay_ms = row.get(start + 1)?;
            state.slowed = state.consecutive_backoffs > 0 || state.extra_delay_ms > 0;
            state.last_retry_after_s = row.get(start + 2)?;
            anyhow::ensure!(
                state.extra_delay_ms <= MAX_BACKOFF_MS && state.consecutive_backoffs < usize::MAX,
                "Invalid saved retry pacing"
            );
            Ok(())
        }
        let mut statement = self.db.prepare(
            "SELECT url,until_ms,backoffs,delay_ms,retry_after FROM crawl_retries ORDER BY rowid",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let key = host(row.get_ref(0)?.as_str()?);
            let remaining = row.get::<_, u64>(1)?.saturating_sub(super::epoch_ms());
            let until = std::time::Instant::now()
                .checked_add(std::time::Duration::from_millis(remaining))
                .ok_or_else(|| anyhow::anyhow!("Invalid saved retry deadline"))?;
            pacing
                .paused
                .entry(key.clone())
                .and_modify(|old| *old = (*old).max(until))
                .or_insert(until);
            let state = hosts.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                HostState::default()
            });
            restore(state, row, 2)?;
        }
        // Pending retry rows also carry pacing for older journals and snapshots.
        // A later committed outcome takes precedence over that older state.
        let mut stmt = self
            .db
            .prepare("SELECT host,backoffs,delay_ms,retry_after FROM crawl_host_pacing")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let state = hosts
                .get_mut(row.get_ref(0)?.as_str()?)
                .ok_or_else(|| anyhow::anyhow!("Unknown saved pacing host"))?;
            restore(state, row, 1)?;
        }
        Ok(())
    }

    pub(super) fn mark_tail(&self) -> i64 {
        self.tail
    }

    pub(super) fn enqueue_in_journal(&self, journal: &CrawlJournal) -> Result<()> {
        journal.enqueue_ready(i64::MIN)
    }

    pub(super) fn finish_in_journal(
        &self,
        journal: &CrawlJournal,
        url: &str,
        record: &Value,
        capture: Option<(&Value, i64)>,
        pacing_update: Option<(&str, &HostState)>,
    ) -> Result<()> {
        let (page, mark) = capture.unzip();
        journal.finish_url_from_ready(url, record, page, mark, |tx| {
            if let Some((key, state)) = pacing_update {
                Self::save_pacing(tx, key, state)?;
            }
            Ok(())
        })
    }
}

impl Drop for CrawlQueue<'_> {
    fn drop(&mut self) {
        let _ = self.db.execute_batch(
            "DROP TABLE IF EXISTS temp.crawl_ready_frontier; DROP TABLE IF EXISTS temp.crawl_visited",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_queue_preserves_fifo_host_skips_and_retry_priority() {
        let db = Connection::open_in_memory().unwrap();
        {
            let mut queue = CrawlQueue::new(&db, false).unwrap();
            let first = "https://example.test/a";
            let later = "https://example.test/b";
            let other = "https://example.test:8443/c";
            for (url, depth) in [(first, 1), (later, 1), (other, 2)] {
                queue.push_back(url, depth).unwrap();
            }
            let mut hosts = HashMap::from([(
                "example.test".into(),
                HostState {
                    active: 1,
                    ..HostState::default()
                },
            )]);
            assert_eq!(queue.pop_dispatchable(&hosts, 1).unwrap().unwrap().0, other);
            assert!(queue.pop_dispatchable(&hosts, 1).unwrap().is_none());
            hosts.clear();
            assert_eq!(queue.pop_dispatchable(&hosts, 1).unwrap().unwrap().0, first);
            queue.push_front(first, 1).unwrap();
            let mut order = Vec::new();
            queue
                .visit(|url, _| {
                    order.push(url.to_owned());
                    Ok(())
                })
                .unwrap();
            assert_eq!(order, [first, later]);
            assert_eq!(queue.pop_dispatchable(&hosts, 1).unwrap().unwrap().0, first);
            assert_eq!(queue.pop_dispatchable(&hosts, 1).unwrap().unwrap().0, later);
            assert!(queue.pop_dispatchable(&hosts, 1).unwrap().is_none());
            assert_eq!(queue.len(), 0);
        }
    }

    #[test]
    fn capped_queue_finishes_shallowest_tier_before_scheduling_deeper_urls() {
        let db = Connection::open_in_memory().unwrap();
        let seed = "https://example.test/seed";
        let shallow = "https://example.test/shallow";
        let deeper = "https://example.test:8443/deep";
        {
            let mut queue = CrawlQueue::new(&db, true).unwrap();
            for (url, depth) in [(shallow, 1), (deeper, 2), (seed, 0)] {
                queue.push_back(url, depth).unwrap();
            }
            let mut hosts = HashMap::from([(
                "example.test".into(),
                HostState {
                    active: 1,
                    ..HostState::default()
                },
            )]);
            assert_eq!(queue.next_depth(), Some(0));
            assert!(queue.pop_dispatchable(&hosts, 1).unwrap().is_none());
            hosts.clear();
            for (url, depth) in [(seed, 0), (shallow, 1), (deeper, 2)] {
                assert_eq!(queue.next_depth(), Some(depth));
                assert_eq!(queue.pop_dispatchable(&hosts, 1).unwrap().unwrap().0, url);
            }
            assert_eq!(queue.next_depth(), None);
        }
    }
}
