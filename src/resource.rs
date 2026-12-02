//! Advisory byte admission for the crawl scheduler. Requests keep their own
//! existing transport limits and running workers are allowed to finish.

const GIB: u64 = 1024 * 1024 * 1024;
const NOMINAL_HEADROOM: u64 = 4 * GIB;
const AUDIT_AND_BROWSER_RESERVE: u64 = GIB;

pub(crate) struct CrawlAdmission {
    #[cfg(any(target_os = "linux", test))]
    worker_bytes: u64,
    slots: usize,
    #[cfg(target_os = "linux")]
    memory: linux::MemoryHeadroom,
}

impl CrawlAdmission {
    pub(crate) fn new(rendered: bool) -> Self {
        // A lossy UTF-8 conversion can coexist with the raw body and expand it
        // by three bytes per input byte. This estimates transport buffers only.
        let mut worker_bytes = 4 * crate::context::RequestOptions::default().max_bytes as u64;
        if rendered {
            let body = crate::browser::MAX_BROWSER_RESPONSE_BYTES as u64;
            let base64 = body.div_ceil(3) * 4;
            let response = (4 * body).max(body + 2 * base64);
            let incoming = tungstenite::protocol::WebSocketConfig::default()
                .max_message_size
                .unwrap_or_default() as u64;
            worker_bytes += response + incoming;
        }
        Self {
            #[cfg(any(target_os = "linux", test))]
            worker_bytes,
            slots: Self::slots_for(worker_bytes, NOMINAL_HEADROOM),
            #[cfg(target_os = "linux")]
            memory: linux::MemoryHeadroom::new(),
        }
    }

    fn slots_for(worker_bytes: u64, headroom: u64) -> usize {
        let capacity = headroom
            .min(NOMINAL_HEADROOM)
            .saturating_sub(AUDIT_AND_BROWSER_RESERVE);
        // An audit's own allocations can contribute to pressure. Always let at
        // least one worker progress without waiting for that memory to disappear.
        (capacity / worker_bytes).max(1) as usize
    }

    pub(crate) fn allows(&mut self, active: usize) -> bool {
        #[cfg(target_os = "linux")]
        if let Some(headroom) = self.memory.sample() {
            self.slots = Self::slots_for(self.worker_bytes, headroom);
        }
        active < self.slots
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::NOMINAL_HEADROOM;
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
                .map_or(NOMINAL_HEADROOM, |kib| kib.saturating_mul(1024));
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
    fn preserves_configured_concurrency_under_normal_headroom() {
        for rendered in [false, true] {
            let mut admission = CrawlAdmission::new(rendered);
            assert!(admission.slots >= 20);
            assert!(admission.allows(0));
        }
    }

    #[test]
    fn pressure_limits_new_work_without_preventing_progress() {
        let admission = CrawlAdmission::new(true);
        assert!(CrawlAdmission::slots_for(admission.worker_bytes, 2 * GIB) < admission.slots);
        assert_eq!(CrawlAdmission::slots_for(admission.worker_bytes, 0), 1);
    }
}
