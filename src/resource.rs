//! Adaptive byte reservations shared by producers, analysis and report readers.

mod arithmetic;
pub(crate) mod json;
pub(crate) mod telemetry;

use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

// Only the representable range limits an automatic run. The process target
// below always applies, including to explicit budgets and individual readers.
pub(crate) const AUTOMATIC: u64 = usize::MAX as u64;

const MIB: u64 = 1024 * 1024;
pub(crate) const WORKER_STACK: usize = 2 * 1024 * 1024;
// These are capacity planning allowances. They do not measure allocations by
// the allocator, runtime, browser bridge, or parser.
use arithmetic::FIXED_BYTES;
const HEADROOM_MARGIN: u64 = 128 * MIB;
const FALLBACK_BYTES: u64 = MIN_BYTES + HEADROOM_MARGIN;
pub(crate) const MIN_BYTES: u64 = 512 * MIB;

/// Apply once, before creating any temporary tables. Changing temp_store
/// on an active connection would discard those tables. These are pager
/// targets, not a hard limit on SQLite's allocator or the OS file cache.
pub(crate) fn configure_database(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "PRAGMA temp_store=FILE;
         PRAGMA mmap_size=0;
         PRAGMA threads=0;
         PRAGMA cache_spill=ON;
         PRAGMA main.cache_size=-1024;
         PRAGMA temp.cache_size=-512;",
    )
}

/// An empty filename selects a private SQLite file, not :memory:.
pub(crate) fn temporary_database() -> rusqlite::Result<rusqlite::Connection> {
    let db = rusqlite::Connection::open("")?;
    configure_database(&db)?;
    Ok(db)
}

pub(crate) fn scratch() -> anyhow::Result<rusqlite::Connection> {
    let db = temporary_database()?;
    db.execute_batch("BEGIN")?;
    Ok(db)
}

/// Independent runs, saved-report readers and exports can overlap. Charge
/// fixed infrastructure once here and once in each run's local upper bound.
/// Always lock the local ledger before this one, never in reverse order.
static PROCESS: LazyLock<Mutex<Process>> = LazyLock::new(|| {
    let ceiling = match std::env::var_os("SONJOO_PROCESS_MEMORY_BYTES") {
        None => AUTOMATIC,
        Some(raw) => raw
            .to_str()
            .and_then(|v| v.parse::<usize>().ok())
            .map(|v| v as u64)
            .filter(|v| *v >= MIN_BYTES)
            .unwrap_or(0),
    };
    Mutex::new(Process {
        ledger: Ledger {
            used: FIXED_BYTES,
            target: 0,
        },
        ceiling,
        sampled: None,
    })
});

struct Process {
    ledger: Ledger,
    ceiling: u64,
    sampled: Option<Instant>,
}

impl Process {
    fn invalid_limit(&self) -> Option<anyhow::Error> {
        (self.ceiling == 0).then(|| anyhow::anyhow!(
            "resource-exhausted: SONJOO_PROCESS_MEMORY_BYTES must be an integer of at least {MIN_BYTES} bytes that fits this platform"
        ))
    }

    fn refresh(&mut self) {
        if self
            .sampled
            .is_some_and(|last| last.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        let available = system_available().unwrap_or(FALLBACK_BYTES);
        self.ledger.retarget(self.ceiling, available);
        if self.ledger.target < MIN_BYTES {
            // Let live leases drain while the minimum working set is unavailable.
            self.ledger.target = 0;
        }
        self.sampled = Some(Instant::now());
    }
}

#[cfg(target_os = "linux")]
fn system_available() -> Option<u64> {
    Some(linux::available())
}

#[cfg(target_os = "macos")]
fn system_available() -> Option<u64> {
    // SAFETY: this parameterless Mach call returns a send right. Keep one
    // for the process lifetime, shared by all samples.
    static HOST: LazyLock<libc::host_t> =
        LazyLock::new(|| unsafe { mach2::mach_init::mach_host_self() });
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: HOST_VM_INFO64_COUNT is the buffer size in Mach integer units.
    // Read the zero-initialized counters only after a successful complete call.
    unsafe {
        let mut stats: libc::vm_statistics64 = std::mem::zeroed();
        if libc::host_statistics64(
            *HOST,
            libc::HOST_VM_INFO64,
            (&raw mut stats).cast(),
            &mut count,
        ) != libc::KERN_SUCCESS
            || count != libc::HOST_VM_INFO64_COUNT
        {
            return None;
        }
        let page = u64::try_from(libc::sysconf(libc::_SC_PAGESIZE)).ok()?;
        (u64::from(stats.free_count) + u64::from(stats.inactive_count)).checked_mul(page)
    }
}

#[cfg(windows)]
fn system_available() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the API requires a writable structure with its byte length set.
    unsafe {
        let mut stats: MEMORYSTATUSEX = std::mem::zeroed();
        stats.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut stats) != 0).then_some(stats.ullAvailPhys)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn system_available() -> Option<u64> {
    None
}

/// Count JSON structure as well as payload. An array of tiny values or a map
/// of short keys can cost much more than a multiplier on the encoded bytes.
/// This is an allowance for Value slots, map entries, growth and copies.
#[derive(Default)]
pub(crate) struct JsonCost {
    quoted: bool,
    escaped: bool,
    pub(crate) bytes: usize,
}
impl std::io::Write for JsonCost {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.add(data)?;
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl JsonCost {
    pub(crate) fn add(&mut self, data: &[u8]) -> std::io::Result<()> {
        let mut slots = 0usize;
        for &b in data {
            if self.escaped {
                self.escaped = false;
            } else if self.quoted && b == b'\\' {
                self.escaped = true;
            } else if b == b'"' {
                self.quoted = !self.quoted;
            } else if !self.quoted && matches!(b, b'{' | b'[' | b',' | b':') {
                slots += 1;
            }
        }
        self.bytes = data
            .len()
            .checked_mul(6)
            .and_then(|n| n.checked_add(slots.checked_mul(192)?))
            .and_then(|n| self.bytes.checked_add(n))
            .ok_or_else(|| std::io::Error::other("resource-exhausted: JSON size overflow"))?;
        Ok(())
    }
    pub(crate) fn estimate(data: &[u8]) -> std::io::Result<usize> {
        let mut cost = Self::default();
        cost.add(data)?;
        Ok(cost.bytes)
    }
}

/// Admission estimate, not an HTML tokenizer or an allocator bound.
/// Account for text and its copies, nodes, attribute slots (including
/// boolean attributes), and repetition of the base in resolved URLs.
/// The DOM parser remains the sole authority on document semantics.
pub(crate) fn html_cost(html: &str, base: &str) -> anyhow::Result<usize> {
    let mut tags = 0usize;
    let mut attributes = 0usize;
    let mut references = 0usize;
    let mut inside = false;
    let mut space = false;
    let bytes = html.as_bytes();
    for (i, &byte) in bytes.iter().enumerate() {
        match byte {
            b'<' => {
                tags += 1;
                inside = true;
                space = false;
                let tail = &bytes[i + 1..];
                if matches!(tail, [b'a'|b'A', sep,..] if sep.is_ascii_whitespace() || *sep==b'/')
                    || tail
                        .get(..3)
                        .is_some_and(|tag| tag.eq_ignore_ascii_case(b"img"))
                {
                    references += 1;
                }
            }
            b'>' => inside = false,
            _ if inside => {
                // Counting runs also overestimates spaces inside quoted values.
                if space && !byte.is_ascii_whitespace() {
                    attributes += 1;
                }
                space = byte.is_ascii_whitespace();
            }
            _ => {}
        }
    }
    html.len()
        .checked_mul(8)
        .and_then(|n| n.checked_add(tags.checked_mul(512)?))
        .and_then(|n| n.checked_add(attributes.checked_mul(128)?))
        .and_then(|n| n.checked_add(references.checked_mul(base.len())?))
        .and_then(|n| n.checked_add(4096))
        .ok_or_else(|| anyhow::anyhow!("resource-exhausted: HTML size overflow"))
}

/// Admission for APIs whose callers explicitly request an owned document.
/// Charge in chunks to keep the ledger out of the per-token JSON hot path.
pub(crate) struct OwnedDocument {
    budget: MemoryBudget,
    cost: JsonCost,
    admitted: usize,
    lease: Option<Reservation>,
}
impl OwnedDocument {
    pub(crate) fn new(budget: MemoryBudget) -> Self {
        Self {
            budget,
            cost: JsonCost::default(),
            admitted: 0,
            lease: None,
        }
    }
    /// Recount the same document after in-place changes. Keep its lease live
    /// throughout and grow it only if the new estimate exceeds admission.
    pub(crate) fn remeasure(&mut self, document: &impl serde::Serialize) -> anyhow::Result<()> {
        self.cost = JsonCost::default();
        serde_json::to_writer(self, document)?;
        Ok(())
    }
    pub(crate) fn sibling(&self) -> Self {
        Self::new(self.budget.clone())
    }
    pub(crate) fn budget(&self) -> &MemoryBudget {
        &self.budget
    }
    fn charge(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.cost.add(data)?;
        self.retain_bytes(0)
    }
    pub(crate) fn retain_bytes(&mut self, bytes: usize) -> std::io::Result<()> {
        self.cost.bytes =
            self.cost.bytes.checked_add(bytes).ok_or_else(|| {
                std::io::Error::other("resource-exhausted: document size overflow")
            })?;
        if self.cost.bytes > self.admitted {
            let bytes = (self.cost.bytes - self.admitted).max(256 * 1024);
            if let Some(lease) = &mut self.lease {
                lease
                    .grow("owned report", bytes)
                    .map_err(std::io::Error::other)?;
            } else {
                self.lease = Some(
                    self.budget
                        .acquire("owned report", bytes)
                        .map_err(std::io::Error::other)?,
                );
            }
            self.admitted += bytes;
        }
        Ok(())
    }
    /// After remeasurement, release only the space used by temporary copies.
    pub(crate) fn trim(&mut self) {
        if let Some(lease) = &mut self.lease {
            lease.release((self.admitted - self.cost.bytes) as u64);
            self.admitted = self.cost.bytes;
        }
    }
    pub(crate) fn decode(
        &mut self,
        reader: &mut dyn std::io::Read,
    ) -> anyhow::Result<serde_json::Value> {
        self.decode_as(reader)
    }
    pub(crate) fn decode_as<T: serde::de::DeserializeOwned>(
        &mut self,
        reader: &mut dyn std::io::Read,
    ) -> anyhow::Result<T> {
        struct Input<'a>(&'a mut dyn std::io::Read, &'a mut OwnedDocument);
        impl std::io::Read for Input<'_> {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.read(out)?;
                self.1.charge(&out[..n])?;
                Ok(n)
            }
        }
        Ok(serde_json::from_reader(std::io::BufReader::new(Input(
            reader, self,
        )))?)
    }
}
impl Default for OwnedDocument {
    fn default() -> Self {
        Self::new(MemoryBudget::reader())
    }
}

impl std::io::Write for OwnedDocument {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.charge(data)?;
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Exact membership for independent ordered scans, with one shared page cache.
#[derive(Default)]
pub(crate) struct Distinct(Option<rusqlite::Connection>);
impl Distinct {
    pub(crate) fn insert(
        &mut self,
        category: usize,
        group: usize,
        field: Option<&str>,
        value: &str,
    ) -> anyhow::Result<bool> {
        if self.0.is_none() {
            let db = scratch()?;
            db.execute_batch(
                "CREATE TABLE seen(category INTEGER,g INTEGER,detail INTEGER,field TEXT,value TEXT,
                PRIMARY KEY(category,g,detail,field,value)) WITHOUT ROWID",
            )?;
            self.0 = Some(db);
        }
        let mut stmt = self
            .0
            .as_ref()
            .unwrap()
            .prepare_cached("INSERT OR IGNORE INTO seen VALUES(?1,?2,?3,?4,?5)")?;
        Ok(stmt.execute(rusqlite::params![
            category,
            group,
            field.is_some(),
            field.unwrap_or_default(),
            value
        ])? == 1)
    }
}

struct Ledger {
    used: u64,
    target: u64,
}

impl Ledger {
    fn retarget(&mut self, ceiling: u64, headroom: u64) {
        let margin = HEADROOM_MARGIN.max(headroom / 8);
        self.target = ceiling.min(headroom.saturating_sub(margin));
    }

    fn reserve_with(&mut self, process: &mut Ledger, bytes: u64) -> Option<()> {
        let (local, shared) =
            arithmetic::reserve_pair(self.used, self.target, process.used, process.target, bytes)?;
        self.used = local;
        process.used = shared;
        Some(())
    }
}

/// The only release path consumes this non-cloneable lease in Drop.
#[must_use]
pub(crate) struct Reservation {
    pub(crate) budget: MemoryBudget,
    bytes: u64,
}

impl Reservation {
    /// Sequential scans reuse the peak charge for one decoded record. The
    /// visitor must own a separate reservation for anything it retains.
    pub(crate) fn cover_json(&mut self, data: &[u8]) -> anyhow::Result<()> {
        let bytes = u64::try_from(JsonCost::estimate(data)?)?;
        if bytes > self.bytes {
            self.grow("JSON record", usize::try_from(bytes - self.bytes)?)?;
        }
        Ok(())
    }

    /// Extend the same lifetime without releasing and reacquiring live bytes.
    pub(crate) fn grow(&mut self, phase: &str, bytes: usize) -> anyhow::Result<()> {
        let bytes = u64::try_from(bytes)?;
        let total = self
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| anyhow::anyhow!("resource-exhausted: {phase} size overflow"))?;
        anyhow::ensure!(
            self.budget.admit(bytes).is_some(),
            "resource-exhausted: {phase} needs {bytes} additional bytes"
        );
        self.bytes = total;
        Ok(())
    }

    fn release(&mut self, bytes: u64) {
        let remaining = self
            .bytes
            .checked_sub(bytes)
            .expect("release exceeds reservation");
        let mut ledger = self.budget.ledger.lock().unwrap();
        let mut process = PROCESS.lock().unwrap();
        let (local, shared) = arithmetic::release_pair(
            ledger.used,
            FIXED_BYTES,
            process.ledger.used,
            FIXED_BYTES,
            bytes,
        )
        .expect("a live reservation belongs to both ledgers");
        ledger.used = local;
        process.ledger.used = shared;
        self.bytes = remaining;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.release(self.bytes);
    }
}

#[derive(Clone)]
pub(crate) struct MemoryBudget {
    ledger: Arc<Mutex<Ledger>>,
    ceiling: u64,
    worker_bytes: u64,
}

impl MemoryBudget {
    pub(crate) fn reader() -> Self {
        Self::new(false, AUTOMATIC).expect("valid report budget")
    }

    pub(crate) fn new(rendered: bool, ceiling: u64) -> anyhow::Result<Self> {
        anyhow::ensure!(
            (MIN_BYTES..=AUTOMATIC).contains(&ceiling),
            "Crawl memory budget must be at least {MIN_BYTES} bytes and fit this platform"
        );
        // A lossy UTF-8 conversion can coexist with the raw body and expand it
        // by three bytes per input byte. Add an allowance for the worker stack.
        let mut worker_bytes =
            4 * crate::context::RequestOptions::default().max_bytes as u64 + WORKER_STACK as u64;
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
        })
    }

    fn with_refreshed_ledgers<T>(&self, check: impl FnOnce(&mut Ledger, &mut Ledger) -> T) -> T {
        let mut ledger = self.ledger.lock().unwrap();
        let mut process = PROCESS.lock().unwrap();
        process.refresh();
        ledger.target = self.ceiling.min(process.ledger.target);
        check(&mut ledger, &mut process.ledger)
    }

    /// Return whether existing reservations still fit both refreshed targets.
    /// Reusing a lease needs no additional headroom.
    pub(crate) fn refresh(&self) -> bool {
        self.with_refreshed_ledgers(|run, shared| {
            run.used <= run.target && shared.used <= shared.target
        })
    }

    // Collection and analysis run consecutively. Keep accounting for live
    // captures when transport workers no longer need a rendering allowance.
    pub(crate) fn share_with(&mut self, source: &Self) {
        if self.ceiling == source.ceiling {
            self.ledger = source.ledger.clone();
        }
    }
    /// Upper bound for queue sizing. Admission still checks both live totals.
    pub(crate) fn worker_capacity(&self, rendered: bool) -> usize {
        // Allow one job to make progress while another waits on I/O even on
        // one core. Renderers otherwise scale one per available CPU.
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        let workers = if rendered {
            cpus.max(2)
        } else {
            cpus.saturating_mul(4)
        };
        let slots = ((self.ceiling - FIXED_BYTES) / self.worker_bytes) as usize;
        slots.min(workers).max(1)
    }

    // For extra overlap, leave one worker's allowance for growing captures.
    pub(crate) fn has_render_headroom(&self) -> bool {
        self.available() as u64 / self.worker_bytes >= 2
    }

    pub(crate) fn reserve(&self) -> Option<Reservation> {
        self.try_reserve(self.worker_bytes)
    }

    // A reusable thread keeps its stack charge while idle. Only its payload
    // reservation travels back to the coordinator with each completed page.
    pub(crate) fn reserve_page(&self) -> Option<Reservation> {
        self.try_reserve(self.worker_bytes - WORKER_STACK as u64)
    }

    pub(crate) fn reserve_stack(&self) -> Option<Reservation> {
        self.try_reserve(WORKER_STACK as u64)
    }

    fn admit(&self, bytes: u64) -> Option<()> {
        self.with_refreshed_ledgers(|run, shared| run.reserve_with(shared, bytes))
    }

    // Workers use the run target sampled at the start of the dispatch batch.
    fn try_reserve(&self, bytes: u64) -> Option<Reservation> {
        let mut ledger = self.ledger.lock().unwrap();
        let mut process = PROCESS.lock().unwrap();
        process.refresh();
        ledger.reserve_with(&mut process.ledger, bytes)?;
        Some(self.lease(bytes))
    }

    fn lease(&self, bytes: u64) -> Reservation {
        Reservation {
            budget: self.clone(),
            bytes,
        }
    }

    pub(crate) fn acquire(&self, phase: &str, bytes: usize) -> anyhow::Result<Reservation> {
        let bytes = u64::try_from(bytes)?;
        self.admit(bytes).ok_or_else(|| {
            let state = self.ledger.lock().unwrap();
            let process = PROCESS.lock().unwrap();
            if let Some(error) = process.invalid_limit() {
                return error;
            }
            anyhow::anyhow!("resource-exhausted: {phase} needs {bytes} bytes, {} reserved, {} effective, {} requested, {} process-wide",
                state.used, arithmetic::effective(state.used, state.target), state.target, process.ledger.used)
        })?;
        Ok(self.lease(bytes))
    }

    pub(crate) fn available(&self) -> usize {
        self.with_refreshed_ledgers(|run, shared| {
            run.target
                .saturating_sub(run.used)
                .min(shared.target.saturating_sub(shared.used)) as usize
        })
    }

    pub(crate) fn exhausted(&self) -> anyhow::Error {
        let ledger = self.ledger.lock().unwrap();
        let effective = arithmetic::effective(ledger.used, ledger.target);
        let process = PROCESS.lock().unwrap();
        if let Some(error) = process.invalid_limit() {
            return error;
        }
        let maximum = if self.ceiling == AUTOMATIC {
            "automatic".to_owned()
        } else {
            format!("{} bytes", self.ceiling)
        };
        let shared = process.ledger.used;
        let target = process.ledger.target;
        let limit = arithmetic::effective(shared, target);
        anyhow::anyhow!(
            "resource-exhausted: crawl worker needs {} bytes, {} bytes reserved, {} bytes effective, {} bytes requested (configured maximum: {maximum}), {shared} of {limit} bytes reserved process-wide (target {target})",
            self.worker_bytes,
            ledger.used,
            effective,
            ledger.target
        )
    }
}

/// Optional cache pages are part of the fixed infrastructure allowance.
/// SQLite page cache targets are advisory, not bounds on allocator consumption.
pub(crate) struct CacheBudget {
    pub(crate) ceiling: u64,
}

impl Default for CacheBudget {
    fn default() -> Self {
        Self { ceiling: AUTOMATIC }
    }
}

impl CacheBudget {
    pub(crate) fn pages(&mut self) -> usize {
        let mut process = PROCESS.lock().unwrap();
        process.refresh();
        let bytes = self.ceiling.min(
            process
                .ledger
                .target
                .saturating_sub(process.ledger.used.saturating_sub(FIXED_BYTES)),
        );
        if bytes <= MIN_BYTES {
            64
        } else if bytes <= 1024 * MIB {
            256
        } else if bytes <= arithmetic::REFERENCE_BYTES {
            1024
        } else {
            2048
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::FALLBACK_BYTES;
    use std::{
        fs,
        path::{Component, Path, PathBuf},
    };

    const CGROUP_ROOT: &str = "/sys/fs/cgroup";
    pub(super) fn available() -> u64 {
        let cgroup = fs::read_to_string("/proc/self/cgroup")
            .ok()
            .and_then(|contents| group_path(&contents))
            .filter(|path| path.join("memory.current").is_file())
            .unwrap_or_else(|| PathBuf::from(CGROUP_ROOT));
        let mut available = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|contents| stat(&contents, "MemAvailable:"))
            .map_or(FALLBACK_BYTES, |kib| kib.saturating_mul(1024));
        for path in cgroup
            .ancestors()
            .take_while(|p| p.starts_with(CGROUP_ROOT))
        {
            let hard = cgroup_value(path, "memory.max");
            let throttle = cgroup_value(path, "memory.high");
            if let Some(limit) = hard.into_iter().chain(throttle).min() {
                let Some(charged) = cgroup_value(path, "memory.current") else {
                    available = available.min(limit).min(FALLBACK_BYTES);
                    continue;
                };
                let inactive_file = fs::read_to_string(path.join("memory.stat"))
                    .ok()
                    .and_then(|contents| stat(&contents, "inactive_file"))
                    .unwrap_or_default();
                // Shared charges indicate pressure for new work. The
                // inactive file cache is usually reclaimable by the OS.
                available =
                    available.min(limit.saturating_sub(charged.saturating_sub(inactive_file)));
            }
        }
        available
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
    use arithmetic::REFERENCE_BYTES;

    #[test]
    fn automatic_and_custom_share_headroom_across_the_reference_boundary() {
        let mut shared = Ledger {
            used: FIXED_BYTES,
            target: 0,
        };
        let mut automatic = Ledger {
            used: FIXED_BYTES,
            target: AUTOMATIC,
        };
        let mut custom = Ledger {
            used: FIXED_BYTES,
            target: 2560 * MIB,
        };
        shared.retarget(AUTOMATIC, 8 * 1024 * MIB);
        custom
            .reserve_with(&mut shared, 2560 * MIB - FIXED_BYTES)
            .unwrap();
        assert!(custom.reserve_with(&mut shared, 1).is_none());
        automatic.reserve_with(&mut shared, 3 * 1024 * MIB).unwrap();
        shared.retarget(AUTOMATIC, 1024 * MIB);
        let used = shared.used;
        assert!(automatic.reserve_with(&mut shared, 1).is_none());
        assert_eq!(arithmetic::effective(shared.used, shared.target), used);
        shared.retarget(AUTOMATIC, 8 * 1024 * MIB);
        automatic.reserve_with(&mut shared, 1).unwrap();
        shared.retarget(REFERENCE_BYTES, 8 * 1024 * MIB);
        assert!(automatic.reserve_with(&mut shared, 1).is_none());
    }

    #[test]
    fn database_policy_applies_to_main_and_temporary_pages() -> anyhow::Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        let db = rusqlite::Connection::open(file.path())?;
        configure_database(&db)?;
        let read = |sql| db.query_row(sql, [], |row| row.get::<_, i64>(0));
        assert_eq!(read("PRAGMA main.cache_size")?, -1024);
        assert_eq!(read("PRAGMA temp.cache_size")?, -512);
        assert_eq!(read("PRAGMA temp_store")?, 1);
        assert_eq!(read("PRAGMA mmap_size")?, 0);
        assert_eq!(read("PRAGMA threads")?, 0);
        assert!(read("PRAGMA cache_spill")? > 0);
        Ok(())
    }

    #[test]
    fn custom_regex_charges_per_live_runtime_and_releases_both() -> anyhow::Result<()> {
        let budget = MemoryBudget::new(false, MIN_BYTES)?;
        let config = serde_json::json!({"search":[{"match":"regex"},{"match":"regex"}],"extract":[{"method":"regex"}]});
        let hold = crate::custom::reserve_regex(&config, &budget)?.unwrap();
        assert_eq!(hold.bytes, 130 * MIB);
        assert!(crate::custom::reserve_regex(&config, &budget).is_err());
        drop(hold);
        assert_eq!(budget.ledger.lock().unwrap().used, FIXED_BYTES);
        Ok(())
    }

    #[test]
    fn structural_charge_survives_split_escapes_and_counts_dense_arrays() {
        let input = br#"["a\",{}",[0,1,2]]"#;
        let mut cost = JsonCost::default();
        for b in input.chunks(1) {
            cost.add(b).unwrap();
        }
        assert_eq!(cost.bytes, JsonCost::estimate(input).unwrap());
        assert_eq!(cost.bytes, 6 * input.len() + 5 * 192);
    }

    #[test]
    fn idle_stack_stays_charged_until_worker_exit() {
        let budget = MemoryBudget::new(false, MIN_BYTES).unwrap();
        let used = || budget.ledger.lock().unwrap().used;
        let stack = budget.reserve_stack().unwrap();
        let page = budget.reserve_page().unwrap();
        assert_eq!(used(), FIXED_BYTES + budget.worker_bytes);
        drop(page);
        assert_eq!(used(), FIXED_BYTES + WORKER_STACK as u64);
        budget.ledger.lock().unwrap().retarget(
            MIN_BYTES,
            FIXED_BYTES + budget.worker_bytes + HEADROOM_MARGIN,
        );
        assert!(budget.reserve().is_none());
        let next = budget.reserve_page().unwrap();
        assert_eq!(used(), FIXED_BYTES + budget.worker_bytes);
        drop(stack);
        assert_eq!(
            used(),
            FIXED_BYTES + budget.worker_bytes - WORKER_STACK as u64
        );
        drop(next);
        assert_eq!(used(), FIXED_BYTES);
    }

    #[test]
    fn admission_stops_at_target_and_cannot_overflow() {
        let admission = MemoryBudget::new(true, REFERENCE_BYTES).unwrap();
        admission.ledger.lock().unwrap().retarget(
            REFERENCE_BYTES,
            FIXED_BYTES + 2 * admission.worker_bytes + HEADROOM_MARGIN,
        );
        let mut first = admission.reserve().unwrap();
        let second = admission.reserve().unwrap();
        assert!(admission.reserve().is_none());
        let before = admission.ledger.lock().unwrap().used;
        assert!(first.grow("overflow", usize::MAX).is_err());
        assert_eq!(admission.ledger.lock().unwrap().used, before);
        assert_eq!(arithmetic::reserve(1, REFERENCE_BYTES, u64::MAX), None);
        assert_eq!(
            arithmetic::reserve_pair(0, 8, REFERENCE_BYTES, REFERENCE_BYTES, 1),
            None
        );
        assert_eq!(
            arithmetic::reserve_pair(1, 3, REFERENCE_BYTES - 2, REFERENCE_BYTES, 2),
            Some((3, REFERENCE_BYTES))
        );
        assert_eq!(arithmetic::release_pair(3, 1, 2, 1, 2), None);
        assert_eq!(arithmetic::release_pair(2, 1, 3, 1, 2), None);
        assert_eq!(arithmetic::release_pair(3, 1, 5, 1, 2), Some((1, 3)));
        drop(first);
        assert!(admission.reserve().is_some());
        drop(second);
        assert_eq!(admission.ledger.lock().unwrap().used, FIXED_BYTES);
    }

    #[test]
    fn concurrent_readers_cannot_overbook_the_same_run() {
        let budget = MemoryBudget::new(false, MIN_BYTES).unwrap();
        let chunk = ((MIN_BYTES - FIXED_BYTES) / 4) as usize;
        let start = std::sync::Barrier::new(8);
        let mut leases = std::thread::scope(|scope| {
            let readers = [(); 8].map(|_| {
                scope.spawn(|| {
                    start.wait();
                    budget.acquire("reader", chunk).ok()
                })
            });
            readers
                .into_iter()
                .filter_map(|r| r.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(leases.len(), 4);
        assert!(leases[0].grow("decode", 1).is_err());
        drop(leases.pop());
        leases[0].grow("decode", chunk).unwrap();
        assert_eq!(budget.available(), 0);
        drop(leases);
        assert_eq!(budget.available(), 4 * chunk);
    }

    #[test]
    fn extra_render_workers_follow_cpu_and_remaining_memory() {
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        let automatic = MemoryBudget::new(true, AUTOMATIC).unwrap();
        assert_eq!(automatic.worker_capacity(true), cpus.max(2));
        let budget = MemoryBudget::new(true, FIXED_BYTES + 2 * automatic.worker_bytes).unwrap();
        assert_eq!(budget.worker_capacity(true), 2);
        let _page = budget.reserve_page().unwrap();
        assert!(!budget.has_render_headroom());
    }

    #[test]
    fn pressure_drains_in_flight_work_before_reducing_effective_budget() {
        let admission = MemoryBudget::new(true, REFERENCE_BYTES).unwrap();
        admission
            .ledger
            .lock()
            .unwrap()
            .retarget(REFERENCE_BYTES, REFERENCE_BYTES + HEADROOM_MARGIN);
        let first = admission.reserve().unwrap();
        let second = admission.reserve().unwrap();
        let target = FIXED_BYTES + admission.worker_bytes;
        admission
            .ledger
            .lock()
            .unwrap()
            .retarget(REFERENCE_BYTES, target + HEADROOM_MARGIN);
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
        admission
            .ledger
            .lock()
            .unwrap()
            .retarget(REFERENCE_BYTES, 0);
        assert!(admission.reserve().is_none());
        admission
            .ledger
            .lock()
            .unwrap()
            .retarget(REFERENCE_BYTES, REFERENCE_BYTES + HEADROOM_MARGIN);
        assert!(admission.reserve().is_some());
    }
}
