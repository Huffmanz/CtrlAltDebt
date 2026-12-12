use ctrl_alt_debt::Reading;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, INVALID_HANDLE_VALUE},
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
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

pub fn logical_cpus() -> io::Result<usize> {
    // SAFETY: ALL_PROCESSOR_GROUPS requests machine capacity across processor groups.
    match unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } {
        0 => Err(io::Error::last_os_error()),
        count => Ok(count as usize),
    }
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
        // SAFETY: the snapshot is live and entry is a sized, writable record.
        let mut found = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
        while found != 0 {
            rows.push(read_process(&entry));
            found = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
        }
        rows
    }
}

fn read_process(entry: &PROCESSENTRY32W) -> Reading {
    let pid = entry.th32ProcessID;
    let name = entry.szExeFile.split(|&unit| unit == 0).next().unwrap();
    let mut reading = Reading {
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
            .rows()
            .iter()
            .find(|row| row.process.pid == std::process::id())
            .expect("the running test process should be listed");
        assert!(!row.process.name.is_empty());
        assert!((0.0..=1.0).contains(&row.cpu_share.unwrap()));
        assert!(row.process.ram_bytes.unwrap() > 0);
        assert!(row.value.unwrap() > 0.0);
        assert!(!row.partial);
    }
}
