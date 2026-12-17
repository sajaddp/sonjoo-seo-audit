use super::Counters;
use mach2::mach_time::{mach_timebase_info, mach_timebase_info_data_t};

fn usage(pid: libc::pid_t) -> Option<libc::rusage_info_v2> {
    // SAFETY: the output buffer matches RUSAGE_INFO_V2 and is only read on success.
    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        (libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut info).cast()) == 0)
            .then_some(info)
    }
}

fn tree(root: u32) -> Option<u64> {
    let mut pending = vec![i32::try_from(root).ok()?];
    let mut children = [0i32; 512];
    let mut total = 0u64;
    for _ in 0..8192 {
        let Some(pid) = pending.pop() else {
            return Some(total);
        };
        let info = usage(pid)?;
        // Child times cover reaped processes. Live helpers are counted separately.
        total = total
            .checked_add(info.ri_user_time)?
            .checked_add(info.ri_system_time)?
            .checked_add(info.ri_child_user_time)?
            .checked_add(info.ri_child_system_time)?;
        // SAFETY: libproc takes the buffer capacity in bytes and returns a PID count.
        let count = unsafe {
            libc::proc_listchildpids(
                pid,
                children.as_mut_ptr().cast(),
                size_of_val(&children) as i32,
            )
        };
        let count = usize::try_from(count).ok()?;
        if count >= children.len() || pending.len() + count > 8192 {
            return None;
        }
        pending.extend_from_slice(&children[..count]);
    }
    None
}

pub(super) fn counters(browser: Option<u32>) -> Counters {
    let own = usage(std::process::id() as i32);
    let mut timebase = mach_timebase_info_data_t::default();
    // SAFETY: the output is a writable Mach timebase. Apple Silicon ticks need conversion.
    let ok = unsafe { mach_timebase_info(&mut timebase) } == libc::KERN_SUCCESS;
    let seconds = |ticks: u64| {
        (ok && timebase.denom != 0)
            .then(|| ticks as f64 * f64::from(timebase.numer) / f64::from(timebase.denom) / 1e9)
    };
    Counters {
        process: own.and_then(|s| seconds(s.ri_user_time.checked_add(s.ri_system_time)?)),
        rss: own.map(|s| s.ri_resident_size),
        browser: browser.map_or(Some(0.), |pid| tree(pid).and_then(seconds)),
    }
}
