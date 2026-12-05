//! Exact ready-queue scheduling for the crawl coordinator.
use super::{host, HostState};
use crate::crawl_store::CrawlJournal;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};

type Entry = (String, String, usize);

struct DiskQueue<'a> {
    db: &'a Connection,
    first: i64,
    tail: i64,
}

impl<'a> DiskQueue<'a> {
    fn new(db: &'a Connection, depths: bool) -> Result<Self> {
        // Durable rows retain in-flight URLs until their result and discoveries commit.
        // This connection-local table indexes only the ready order of the current run.
        db.execute_batch(
            "PRAGMA temp_store=FILE;
             PRAGMA temp.cache_size=-2048;
             CREATE TEMP TABLE crawl_ready_frontier (
                 position INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE,
                 host TEXT NOT NULL, depth INTEGER NOT NULL
             );",
        )?;
        let queue = Self {
            db,
            first: 0,
            tail: 0,
        };
        db.execute_batch(
            "CREATE INDEX temp.crawl_ready_host ON crawl_ready_frontier(host, position)",
        )?;
        if depths {
            db.execute_batch(
                "CREATE INDEX temp.crawl_ready_depth ON crawl_ready_frontier(depth, position);
                 CREATE INDEX temp.crawl_ready_host_depth ON crawl_ready_frontier(host, depth, position)",
            )?;
        }
        Ok(queue)
    }

    fn insert(&mut self, url: &str, host: &str, depth: usize, front: bool) -> Result<()> {
        let position = if front {
            self.first -= 1;
            self.first
        } else {
            let position = self.tail;
            self.tail += 1;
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

    fn visit(&self, mut visit: impl FnMut(&str, &str)) -> Result<()> {
        let mut statement = self
            .db
            .prepare_cached("SELECT url,host FROM temp.crawl_ready_frontier ORDER BY position")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            visit(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?);
        }
        Ok(())
    }
}

impl Drop for DiskQueue<'_> {
    fn drop(&mut self) {
        let _ = self
            .db
            .execute_batch("DROP TABLE IF EXISTS temp.crawl_ready_frontier");
    }
}

enum Storage<'a> {
    Memory(VecDeque<Entry>),
    Disk(DiskQueue<'a>),
}

pub(super) struct CrawlQueue<'a> {
    storage: Storage<'a>,
    host_counts: HashMap<String, usize>,
    depths: Option<BTreeMap<usize, usize>>,
    len: usize,
}

impl<'a> CrawlQueue<'a> {
    pub(super) fn new(db: Option<&'a Connection>, depth_ordered: bool) -> Result<Self> {
        let storage = match db {
            Some(db) => Storage::Disk(DiskQueue::new(db, depth_ordered)?),
            None => Storage::Memory(VecDeque::new()),
        };
        Ok(Self {
            storage,
            host_counts: HashMap::new(),
            depths: depth_ordered.then(BTreeMap::new),
            len: 0,
        })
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

    pub(super) fn push_back(&mut self, url: String, depth: usize) -> Result<()> {
        self.push(url, depth, false)
    }

    pub(super) fn push_front(&mut self, url: String, depth: usize) -> Result<()> {
        self.push(url, depth, true)
    }

    fn push(&mut self, url: String, depth: usize, front: bool) -> Result<()> {
        let host = host(&url);
        match &mut self.storage {
            Storage::Memory(items) => {
                let entry = (url, host.clone(), depth);
                if front {
                    items.push_front(entry);
                } else {
                    items.push_back(entry);
                }
            }
            Storage::Disk(queue) => queue.insert(&url, &host, depth, front)?,
        }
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
                .is_none_or(|state| state.abandoned || state.active < limit)
        };
        // A sitemap can load the entire same-host frontier before the first fetch.
        // Wait for a worker event if every host is already at its concurrency limit.
        if !self.host_counts.keys().any(|host| ready(host)) {
            return Ok(None);
        }
        let depth = self.next_depth();
        let pair = match &mut self.storage {
            Storage::Memory(items) => items
                .iter()
                .position(|(_, host, tier)| depth.is_none_or(|depth| *tier == depth) && ready(host))
                .and_then(|index| items.remove(index))
                .map(|(url, host, _)| (url, host)),
            Storage::Disk(queue) => queue.pop(
                self.host_counts
                    .keys()
                    .filter(|host| ready(host))
                    .map(String::as_str),
                self.host_counts.len() == 1,
                depth,
            )?,
        };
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

    pub(super) fn visit(&self, mut visit: impl FnMut(&str, &str)) -> Result<()> {
        match &self.storage {
            Storage::Memory(items) => {
                for (url, host, _) in items {
                    visit(url, host);
                }
                Ok(())
            }
            Storage::Disk(queue) => queue.visit(visit),
        }
    }

    pub(super) fn mark_tail(&self) -> i64 {
        match &self.storage {
            Storage::Memory(items) => items.len() as i64,
            Storage::Disk(queue) => queue.tail,
        }
    }

    pub(super) fn enqueue_in_journal(&self, journal: &CrawlJournal) -> Result<()> {
        match &self.storage {
            Storage::Memory(items) => {
                journal.enqueue(items.iter().map(|(url, _, depth)| (url.as_str(), *depth)))
            }
            Storage::Disk(_) => journal.enqueue_ready(i64::MIN),
        }
    }

    pub(super) fn finish_in_journal(
        &self,
        journal: &CrawlJournal,
        url: &str,
        record: &Value,
        page: &Value,
        mark: i64,
    ) -> Result<()> {
        match &self.storage {
            Storage::Memory(items) => journal.finish_url(
                url,
                record,
                Some(page),
                items
                    .iter()
                    .skip(mark as usize)
                    .map(|(url, _, depth)| (url.as_str(), *depth)),
            ),
            Storage::Disk(_) => journal.finish_url_from_ready(url, record, Some(page), mark),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_queue_preserves_fifo_host_skips_and_retry_priority() {
        let db = Connection::open_in_memory().unwrap();
        for connection in [None, Some(&db)] {
            let mut queue = CrawlQueue::new(connection, false).unwrap();
            let first = "https://example.test/a";
            let later = "https://example.test/b";
            let other = "https://example.test:8443/c";
            for (url, depth) in [(first, 1), (later, 1), (other, 2)] {
                queue.push_back(url.into(), depth).unwrap();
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
            queue.push_front(first.into(), 1).unwrap();
            let mut order = Vec::new();
            queue.visit(|url, _| order.push(url.to_owned())).unwrap();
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
        for connection in [None, Some(&db)] {
            let mut queue = CrawlQueue::new(connection, true).unwrap();
            for (url, depth) in [(shallow, 1), (deeper, 2), (seed, 0)] {
                queue.push_back(url.into(), depth).unwrap();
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
