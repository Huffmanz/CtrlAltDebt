use ctrl_alt_debt::{Origin, Reading};
use std::collections::HashSet;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, HWND, INVALID_HANDLE_VALUE, LPARAM},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
        },
        Threading::{
            ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetProcessTimes, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
    },
    UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
};

pub fn logical_cpus() -> io::Result<usize> {
    // SAFETY: ALL_PROCESSOR_GROUPS requests machine capacity across processor groups.
    match unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } {
        0 => Err(io::Error::last_os_error()),
        count => Ok(count as usize),
    }
}

unsafe extern "system" fn collect_window(window: HWND, data: LPARAM) -> i32 {
    // SAFETY: EnumWindows calls synchronously with our live set and a window handle.
    unsafe {
        if IsWindowVisible(window) != 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            (*(data as *mut HashSet<u32>)).insert(pid);
        }
    }
    1
}

pub struct Collector;

impl Collector {
    pub fn new() -> Self {
        Self
    }

    pub fn snapshot(&mut self) -> Vec<Reading> {
        // SAFETY: process enumeration ignores the PID. Own the snapshot until enumeration ends.
        let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if raw == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut rows = Vec::new();
        let mut visible = HashSet::<u32>::new();
        // SAFETY: the callback borrows visible only for the duration of enumeration.
        unsafe {
            EnumWindows(
                Some(collect_window),
                std::ptr::from_mut(&mut visible) as LPARAM,
            );
        }
        // SAFETY: the snapshot is live and entry is a sized, writable record.
        let mut found = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
        while found != 0 {
            rows.push(read_process(&entry, visible.contains(&entry.th32ProcessID)));
            found = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
        }
        rows
    }
}

fn read_process(entry: &PROCESSENTRY32W, has_window: bool) -> Reading {
    let pid = entry.th32ProcessID;
    let name = entry.szExeFile.split(|&unit| unit == 0).next().unwrap();
    let mut reading = Reading {
        origin: Origin::Unknown,
        pid,
        name: String::from_utf16_lossy(name),
        started: None,
        cpu_time: None,
        ram_bytes: None,
        ram_approximate: false,
    };
    // SAFETY: query only. Use one owned handle for both counters, even if the PID is reused.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return reading;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut path = [0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: len is the writable buffer capacity in UTF-16 units.
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len)
    } != 0
    {
        reading.origin = Origin::Windows {
            path: String::from_utf16_lossy(&path[..len as usize]),
            parent: entry.th32ParentProcessID,
            has_window,
        };
    }
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: all four outputs are distinct writable FILETIMEs.
    if unsafe { GetProcessTimes(process.as_raw_handle(), created, exited, kernel, user) } != 0 {
        reading.started = Some(ticks(created));
        let total = ticks(kernel) + ticks(user);
        reading.cpu_time = Some(Duration::from_nanos(total * 100));
    }
    if let Some((bytes, approximate)) = working_set(&process) {
        reading.ram_bytes = Some(bytes);
        reading.ram_approximate = approximate;
    }
    reading
}

fn ticks(time: &FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn working_set(process: &OwnedHandle) -> Option<(u64, bool)> {
    // Older Windows versions may only fill the base counters. Zero is a valid private size.
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };
    // SAFETY: EX2 begins with the base record and has space for either requested size.
    for size in [
        size_of::<PROCESS_MEMORY_COUNTERS_EX2>(),
        size_of::<PROCESS_MEMORY_COUNTERS>(),
    ] {
        counters.cb = size as u32;
        let ptr = std::ptr::from_mut(&mut counters).cast();
        if unsafe { K32GetProcessMemoryInfo(process.as_raw_handle(), ptr, counters.cb) } != 0 {
            return if size == size_of::<PROCESS_MEMORY_COUNTERS_EX2>()
                && counters.PrivateWorkingSetSize != usize::MAX
            {
                Some((counters.PrivateWorkingSetSize as u64, false))
            } else {
                Some((counters.WorkingSetSize as u64, true))
            };
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use ctrl_alt_debt::Monitor;
    use std::time::Instant;

    #[test]
    fn live_monitor_prices_the_current_windows_process() {
        let mut monitor = Monitor::new(logical_cpus().unwrap());
        let mut collector = Collector::new();
        monitor.set_prices("400", "10");
        let start = Instant::now();
        monitor.sample(Duration::ZERO, collector.snapshot());
        std::thread::sleep(Duration::from_secs(1));
        monitor.sample(start.elapsed(), collector.snapshot());

        let row = monitor
            .unmatched()
            .iter()
            .chain(monitor.apps().iter().flat_map(|app| &app.processes))
            .find(|row| row.process.pid == std::process::id())
            .expect("the running test process should be listed");
        assert!(!row.process.name.is_empty());
        assert!((0.0..=1.0).contains(&row.usage.cpu_share.unwrap()));
        assert!(row.process.ram_bytes.unwrap() > 0);
        assert!(row.usage.value.unwrap() > 0.0);
        assert!(!row.usage.partial);
    }
}
