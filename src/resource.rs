//! Adaptive reservations for live crawl workers and their queued results.

mod arithmetic;

use std::sync::{Arc, Mutex};

pub(crate) use arithmetic::MAX_BYTES;

const MIB: u64 = 1024 * 1024;
// These are capacity planning allowances. They do not measure allocations by
// the allocator, runtime, browser bridge, or parser.
const FIXED_BYTES: u64 = 256 * MIB;
const HEADROOM_MARGIN: u64 = 128 * MIB;
const FALLBACK_BYTES: u64 = 512 * MIB + HEADROOM_MARGIN;
pub(crate) const MIN_BYTES: u64 = 512 * MIB;

struct Ledger {
    used: u64,
    target: u64,
}

/// The only release path consumes this non-cloneable lease in Drop.
#[must_use]
pub(crate) struct CrawlReservation {
    ledger: Arc<Mutex<Ledger>>,
    bytes: u64,
}

impl Drop for CrawlReservation {
    fn drop(&mut self) {
        let mut ledger = self.ledger.lock().unwrap();
        ledger.used = arithmetic::release(ledger.used, FIXED_BYTES, self.bytes)
            .expect("a live crawl reservation belongs to its ledger");
    }
}

pub(crate) struct CrawlAdmission {
    ledger: Arc<Mutex<Ledger>>,
    ceiling: u64,
    worker_bytes: u64,
    #[cfg(target_os = "linux")]
    memory: linux::MemoryHeadroom,
}

impl CrawlAdmission {
    pub(crate) fn new(rendered: bool, ceiling: u64) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (MIN_BYTES..=MAX_BYTES).contains(&ceiling),
            "Crawl memory budget must be between {MIN_BYTES} and {MAX_BYTES} bytes"
        );
        // A lossy UTF-8 conversion can coexist with the raw body and expand it
        // by three bytes per input byte. Add an allowance for the worker stack.
        let mut worker_bytes =
            4 * crate::context::RequestOptions::default().max_bytes as u64 + 2 * MIB;
        if rendered {
            let body = crate::browser::MAX_BROWSER_RESPONSE_BYTES as u64;
            let base64 = body.div_ceil(3) * 4;
            let response = (4 * body).max(body + 2 * base64);
            let incoming = tungstenite::protocol::WebSocketConfig::default()
                .max_message_size
                .unwrap_or_default() as u64;
            worker_bytes += response + incoming;
        }
        Ok(Self {
            ledger: Arc::new(Mutex::new(Ledger {
                used: FIXED_BYTES,
                target: ceiling.min(FALLBACK_BYTES - HEADROOM_MARGIN),
            })),
            ceiling,
            worker_bytes,
            #[cfg(target_os = "linux")]
            memory: linux::MemoryHeadroom::new(),
        })
    }

    #[cfg(any(target_os = "linux", test))]
    fn observe_headroom(&mut self, headroom: u64) {
        self.ledger.lock().unwrap().target =
            self.ceiling.min(headroom.saturating_sub(HEADROOM_MARGIN));
    }

    pub(crate) fn refresh(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(headroom) = self.memory.sample() {
            self.observe_headroom(headroom);
        }
    }

    pub(crate) fn reserve(&self) -> Option<CrawlReservation> {
        let mut ledger = self.ledger.lock().unwrap();
        ledger.used = arithmetic::reserve(ledger.used, ledger.target, self.worker_bytes)?;
        Some(CrawlReservation {
            ledger: Arc::clone(&self.ledger),
            bytes: self.worker_bytes,
        })
    }

    pub(crate) fn exhausted(&self) -> anyhow::Error {
        let ledger = self.ledger.lock().unwrap();
        let effective = arithmetic::effective(ledger.used, ledger.target);
        anyhow::anyhow!(
            "resource-exhausted: crawl worker needs {} bytes, {} bytes reserved, {} bytes effective, {} bytes requested (configured maximum: {} bytes)",
            self.worker_bytes,
            ledger.used,
            effective,
            ledger.target,
            self.ceiling
        )
    }
}

/// Optional cache pages are part of the fixed infrastructure allowance.
/// SQLite page cache targets are advisory, not bounds on allocator consumption.
pub(crate) struct CacheBudget {
    pub(crate) ceiling: u64,
    available: u64,
    #[cfg(target_os = "linux")]
    memory: Option<linux::MemoryHeadroom>,
}

impl Default for CacheBudget {
    fn default() -> Self {
        Self {
            ceiling: MAX_BYTES,
            available: MIN_BYTES,
            #[cfg(target_os = "linux")]
            memory: None,
        }
    }
}

impl CacheBudget {
    pub(crate) fn pages(&mut self) -> usize {
        #[cfg(target_os = "linux")]
        if let Some(headroom) = self
            .memory
            .get_or_insert_with(linux::MemoryHeadroom::new)
            .sample()
        {
            self.available = headroom.saturating_sub(HEADROOM_MARGIN);
        }
        let bytes = self.ceiling.min(self.available);
        if bytes <= MIN_BYTES {
            64
        } else if bytes <= 1024 * MIB {
            256
        } else {
            1024
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::FALLBACK_BYTES;
    use std::{
        fs,
        path::{Component, Path, PathBuf},
        time::{Duration, Instant},
    };

    const CGROUP_ROOT: &str = "/sys/fs/cgroup";
    const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

    pub(super) struct MemoryHeadroom {
        cgroup: PathBuf,
        sampled: Option<Instant>,
    }

    impl MemoryHeadroom {
        pub(super) fn new() -> Self {
            let cgroup = fs::read_to_string("/proc/self/cgroup")
                .ok()
                .and_then(|contents| group_path(&contents))
                .filter(|path| path.join("memory.current").is_file())
                .unwrap_or_else(|| PathBuf::from(CGROUP_ROOT));
            Self {
                cgroup,
                sampled: None,
            }
        }

        pub(super) fn sample(&mut self) -> Option<u64> {
            let now = Instant::now();
            if self
                .sampled
                .is_some_and(|last| now.duration_since(last) < SAMPLE_INTERVAL)
            {
                return None;
            }
            self.sampled = Some(now);
            let mut available = fs::read_to_string("/proc/meminfo")
                .ok()
                .and_then(|contents| stat(&contents, "MemAvailable:"))
                .map_or(FALLBACK_BYTES, |kib| kib.saturating_mul(1024));
            for path in self.cgroup.ancestors() {
                let hard = cgroup_value(path, "memory.max");
                let throttle = cgroup_value(path, "memory.high");
                if let Some((limit, charged)) = hard
                    .into_iter()
                    .chain(throttle)
                    .min()
                    .and_then(|limit| cgroup_value(path, "memory.current").map(|n| (limit, n)))
                {
                    let inactive_file = fs::read_to_string(path.join("memory.stat"))
                        .ok()
                        .and_then(|contents| stat(&contents, "inactive_file"))
                        .unwrap_or_default();
                    // Shared charges indicate pressure for new work. The
                    // inactive file cache is usually reclaimable by the OS.
                    available =
                        available.min(limit.saturating_sub(charged.saturating_sub(inactive_file)));
                }
                if path == Path::new(CGROUP_ROOT) {
                    break;
                }
            }
            Some(available)
        }
    }

    fn group_path(contents: &str) -> Option<PathBuf> {
        let group = contents.lines().find_map(|line| line.strip_prefix("0::"))?;
        let relative = Path::new(group).strip_prefix("/").ok()?;
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            .then(|| Path::new(CGROUP_ROOT).join(relative))
    }

    fn stat(contents: &str, name: &str) -> Option<u64> {
        contents.lines().find_map(|line| {
            let mut parts = line.split_ascii_whitespace();
            (parts.next()? == name).then_some(())?;
            parts.next()?.parse().ok()
        })
    }

    fn cgroup_value(path: &Path, name: &str) -> Option<u64> {
        fs::read_to_string(path.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_unified_path_and_complete_stat_names() {
            assert_eq!(group_path("0::/\n"), Some(PathBuf::from(CGROUP_ROOT)));
            assert_eq!(
                group_path("6:cpuset:/\n0::/services/audit\n"),
                Some(Path::new(CGROUP_ROOT).join("services/audit"))
            );
            assert_eq!(group_path("0::/../memory\n"), None);
            assert_eq!(stat("MemAvailable: 9212 kB\n", "MemAvailable:"), Some(9212));
            assert_eq!(stat("inactive_file_other 8\n", "inactive_file"), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_stops_at_target_and_cannot_overflow() {
        let mut admission = CrawlAdmission::new(true, MAX_BYTES).unwrap();
        admission.observe_headroom(FIXED_BYTES + 2 * admission.worker_bytes + HEADROOM_MARGIN);
        let first = admission.reserve().unwrap();
        let second = admission.reserve().unwrap();
        assert!(admission.reserve().is_none());
        assert_eq!(arithmetic::reserve(1, MAX_BYTES, u64::MAX), None);
        drop(first);
        assert!(admission.reserve().is_some());
        drop(second);
        assert_eq!(admission.ledger.lock().unwrap().used, FIXED_BYTES);
    }

    #[test]
    fn pressure_drains_in_flight_work_before_reducing_effective_budget() {
        let mut admission = CrawlAdmission::new(true, MAX_BYTES).unwrap();
        admission.observe_headroom(MAX_BYTES + HEADROOM_MARGIN);
        let first = admission.reserve().unwrap();
        let second = admission.reserve().unwrap();
        let target = FIXED_BYTES + admission.worker_bytes;
        admission.observe_headroom(target + HEADROOM_MARGIN);
        let effective = || {
            let ledger = admission.ledger.lock().unwrap();
            arithmetic::effective(ledger.used, ledger.target)
        };
        assert!(effective() > target);
        assert!(admission.reserve().is_none());
        let dropped = std::thread::spawn(move || drop(first));
        dropped.join().unwrap();
        assert_eq!(effective(), target);
        assert!(admission.reserve().is_none());
        drop(second);
        assert!(admission.reserve().is_some());
        admission.observe_headroom(0);
        assert!(admission.reserve().is_none());
        admission.observe_headroom(MAX_BYTES + HEADROOM_MARGIN);
        assert!(admission.reserve().is_some());
    }
}
