//! One live sample per active Dashboard/MCP audit. Never stored in audit evidence.
use super::{AUTOMATIC, MemoryBudget, arithmetic};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Source {
    budget: Option<MemoryBudget>,
    browser: Option<u32>,
}

// Only the audit coordinator installs the actual collection/analysis ledger
// and launches the browser. Readers and concurrent exports use other ledgers.
thread_local! {
    static CURRENT: RefCell<Weak<Mutex<Source>>> = const { RefCell::new(Weak::new()) };
}

pub(crate) fn bind(budget: &MemoryBudget) {
    if let Some(source) = CURRENT.with_borrow(Weak::upgrade) {
        source.lock().unwrap().budget = Some(budget.clone());
    }
}

pub(crate) struct Browser(Option<Arc<Mutex<Source>>>);
impl Browser {
    pub(crate) fn register(pid: u32) -> Self {
        let source = CURRENT.with_borrow(Weak::upgrade);
        if let Some(source) = &source {
            source.lock().unwrap().browser = Some(pid);
        }
        Self(source)
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        if let Some(source) = &self.0 {
            source.lock().unwrap().browser = None;
        }
    }
}

#[derive(Default)]
struct Counters {
    process: Option<f64>,
    rss: Option<u64>,
    browser: Option<f64>,
}

#[cfg(target_os = "linux")]
fn counters(browser: Option<u32>) -> Counters {
    // All Sonjoo audit helpers run in-process. Only registered external
    // browser roots are traversed. Never attribute their RSS to Sonjoo.
    fn stat(pid: u32) -> Option<(u64, u64, u64, u32)> {
        let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let mut fields = s.rsplit_once(')')?.1.split_whitespace();
        let parent = fields.nth(1)?.parse().ok()?;
        let mut fields = fields.skip(9);
        let mut next = || fields.next()?.parse::<u64>().ok();
        let ticks = next()?.checked_add(next()?)?;
        let reaped = next()?.checked_add(next()?)?;
        Some((ticks, reaped, fields.nth(6)?.parse().ok()?, parent))
    }
    fn tree(root: u32) -> Option<u64> {
        // /proc/<pid>/task/*/children requires optional kernel support.
        // Bound the snapshot even on busy shared hosts. Keep only parent IDs
        // and CPU ticks, and only sum descendants of this audit's browser.
        let mut children = std::collections::HashMap::<u32, Vec<(u32, u64)>>::new();
        let (own, reaped, _, _) = stat(root)?;
        for (i, entry) in std::fs::read_dir("/proc").ok()?.enumerate() {
            if i >= 8192 {
                return None;
            }
            let Ok(pid) = entry.ok()?.file_name().to_str()?.parse::<u32>() else {
                continue;
            };
            if pid != root
                && let Some((ticks, reaped, _, parent)) = stat(pid)
            {
                children
                    .entry(parent)
                    .or_default()
                    .push((pid, ticks.checked_add(reaped)?));
            }
        }
        let mut pending = vec![(root, own.checked_add(reaped)?)];
        let mut total = 0u64;
        while let Some((pid, ticks)) = pending.pop() {
            total = total.checked_add(ticks)?;
            if let Some(descendants) = children.remove(&pid) {
                pending.extend(descendants);
            }
        }
        Some(total)
    }
    // SAFETY: sysconf only reads the indicated system constants.
    let (ticks, size) = unsafe {
        (
            libc::sysconf(libc::_SC_CLK_TCK),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    let own = stat(std::process::id());
    let seconds = |n: u64| {
        if ticks > 0 {
            Some(n as f64 / ticks as f64)
        } else {
            None
        }
    };
    Counters {
        process: own.and_then(|s| seconds(s.0)),
        rss: own.and_then(|s| s.2.checked_mul(u64::try_from(size).ok()?)),
        browser: browser.map_or(Some(0.), |pid| tree(pid).and_then(seconds)),
    }
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::counters;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::counters;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn counters(browser: Option<u32>) -> Counters {
    Counters {
        browser: browser.is_none().then_some(0.),
        ..Default::default()
    }
}

fn usage(start: Option<f64>, end: Option<f64>, elapsed: Duration) -> Option<f64> {
    let delta = end? - start?;
    (delta >= 0. && elapsed >= Duration::from_millis(100))
        .then(|| (delta * 1000. / elapsed.as_secs_f64()).round() / 10.)
}

fn memory(budget: &MemoryBudget) -> Value {
    let ledger = budget.ledger.lock().unwrap();
    let ceiling = (budget.ceiling != AUTOMATIC).then_some(budget.ceiling);
    json!({"policy":if ceiling.is_some(){"custom"}else{"automatic"},"maximumBytes":ceiling,
        "targetBytes":ledger.target,"reservedBytes":ledger.used,
        "effectiveBytes":arithmetic::effective(ledger.used,ledger.target),
        "reductionPending":ledger.used>ledger.target})
}

pub(crate) fn monitor<T>(progress: &(impl Fn(Value) + Sync), audit: impl FnOnce() -> T) -> T {
    let source = Arc::new(Mutex::new(Source::default()));
    CURRENT.set(Arc::downgrade(&source));
    std::thread::scope(|scope| {
        let (stop, rx) = mpsc::channel::<()>();
        let sample = move || {
            let mut last = Instant::now();
            let mut previous = counters(None);
            let mut peak = previous.rss;
            loop {
                let done = rx
                    .recv_timeout(Duration::from_secs(1))
                    .is_err_and(|e| e == mpsc::RecvTimeoutError::Disconnected);
                let (budget, browser) = {
                    let current = source.lock().unwrap();
                    (current.budget.clone(), current.browser)
                };
                let now = Instant::now();
                let elapsed = now - last;
                if done && elapsed < Duration::from_millis(100) && budget.is_none() {
                    break;
                }
                let current = counters(browser);
                peak = peak.max(current.rss);
                if let Some(budget) = budget {
                    let mut mem = memory(&budget);
                    mem["processBytes"] = json!(current.rss);
                    mem["peakSampledBytes"] = json!(peak);
                    mem["accounting"] = json!(current.rss.map(|_| if cfg!(windows) {
                        "working set"
                    } else {
                        "RSS"
                    }));
                    let sonjoo = usage(previous.process, current.process, elapsed);
                    let browser = usage(previous.browser, current.browser, elapsed);
                    let combined = sonjoo
                        .zip(browser)
                        .map(|(a, b)| ((a + b) * 10.).round() / 10.);
                    progress(
                        json!({"resources":{"memory":mem,"cpu":{"intervalMs":elapsed.as_millis(),"sonjooPercent":sonjoo,"browserPercent":browser,"combinedPercent":combined}}}),
                    );
                }
                if done {
                    break;
                }
                previous = current;
                last = now;
            }
        };
        // Failure to allocate a sampler thread must not prevent an audit.
        let _sampler = std::thread::Builder::new()
            .name("audit-resources".into())
            .spawn_scoped(scope, sample);
        let result = audit();
        drop(stop);
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    #[test]
    fn native_sampler_reads_this_process_and_a_registered_tree() {
        let initial = counters(None);
        assert!(initial.rss.is_some_and(|n| n > 0));
        assert_eq!(initial.browser, Some(0.));
        let current = counters(Some(std::process::id()));
        assert!(current.process.unwrap() >= initial.process.unwrap());
        assert!(current.browser.unwrap() >= current.process.unwrap());
    }

    #[test]
    fn live_samples_keep_pending_reservations_separate_from_limits() {
        let budget = MemoryBudget::new(false, super::super::MIN_BYTES).unwrap();
        let base = super::super::FIXED_BYTES;
        let reservation = budget.try_reserve(1024).unwrap();
        budget.ledger.lock().unwrap().target = base + 512;
        let sample = memory(&budget);
        assert_eq!(sample["policy"], "custom");
        assert_eq!(sample["maximumBytes"], super::super::MIN_BYTES);
        assert_eq!(sample["effectiveBytes"], base + 1024);
        assert_eq!(sample["targetBytes"], base + 512);
        assert_eq!(sample["reductionPending"], true);
        drop(reservation);
        assert_eq!(memory(&budget)["reductionPending"], false);
        assert_eq!(
            usage(Some(1.), Some(2.5), Duration::from_secs(1)),
            Some(150.)
        );
        assert_eq!(usage(Some(2.), Some(1.), Duration::from_secs(1)), None);
        assert_eq!(usage(None, Some(0.), Duration::from_secs(1)), None);
    }
    #[test]
    fn browser_registration_ends_on_drop_and_audit_samples_do_not_leak() {
        let latest = Mutex::new(Value::Null);
        monitor(&|update| *latest.lock().unwrap() = update, || {
            bind(&MemoryBudget::new(false, AUTOMATIC).unwrap());
            let source = CURRENT.with_borrow(Weak::upgrade).unwrap();
            let guard = Browser::register(123);
            assert_eq!(source.lock().unwrap().browser, Some(123));
            drop(guard);
            assert!(source.lock().unwrap().browser.is_none());
        });
        assert!(CURRENT.with_borrow(Weak::upgrade).is_none());
        let sample = latest.into_inner().unwrap();
        assert_eq!(sample["resources"]["memory"]["policy"], "automatic");
        assert!(sample["resources"]["memory"]["maximumBytes"].is_null());
    }
}
