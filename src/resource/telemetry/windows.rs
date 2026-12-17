use super::Counters;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{
            GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

fn seconds(handle: HANDLE) -> Option<f64> {
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    // SAFETY: the process handle remains live and each output is a separate FILETIME.
    unsafe {
        let mut times = [FILETIME::default(); 4];
        let [start, end, kernel, user] = &mut times;
        (GetProcessTimes(handle, start, end, kernel, user) != 0)
            .then(|| (ticks(*kernel) + ticks(*user)) as f64 / 1e7)
    }
}

fn tree(root: u32) -> Option<f64> {
    let mut children = std::collections::HashMap::<u32, Vec<u32>>::new();
    // SAFETY: take ownership only of valid handles. ToolHelp requires dwSize on entry.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        let mut count = 0;
        while found != 0 {
            count += 1;
            if count > 8192 {
                return None;
            }
            children
                .entry(entry.th32ParentProcessID)
                .or_default()
                .push(entry.th32ProcessID);
            found = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
        if GetLastError() != ERROR_NO_MORE_FILES {
            return None;
        }
    }
    let mut pending = vec![root];
    let mut total = 0.;
    while let Some(pid) = pending.pop() {
        // SAFETY: query only this browser tree and close each opened handle after use.
        let process = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            OwnedHandle::from_raw_handle(handle)
        };
        total += seconds(process.as_raw_handle())?;
        if let Some(ids) = children.remove(&pid) {
            pending.extend(ids);
        }
    }
    Some(total)
}

pub(super) fn counters(browser: Option<u32>) -> Counters {
    // SAFETY: the current process pseudo-handle needs no cleanup. The writable
    // buffer and its length match PROCESS_MEMORY_COUNTERS.
    let (process, rss) = unsafe {
        let handle = GetCurrentProcess();
        let mut mem = PROCESS_MEMORY_COUNTERS::default();
        let rss = (K32GetProcessMemoryInfo(
            handle,
            &mut mem,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ) != 0)
            .then_some(mem.WorkingSetSize as u64);
        (seconds(handle), rss)
    };
    Counters {
        process,
        rss,
        browser: browser.map_or(Some(0.), tree),
    }
}
