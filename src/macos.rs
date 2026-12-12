use ctrl_alt_debt::{Origin, Reading};
use std::{mem::MaybeUninit, time::Duration};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

pub struct Collector {
    system: System,
    seconds_per_tick: f64,
}

impl Collector {
    pub fn new() -> Self {
        let mut scale = mach2::mach_time::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: scale is a writable Mach timebase record.
        assert_eq!(
            unsafe { mach2::mach_time::mach_timebase_info(&mut scale) },
            0
        );
        Self {
            system: System::new().expect("macOS process collection unavailable"),
            seconds_per_tick: f64::from(scale.numer) / f64::from(scale.denom) / 1e9,
        }
    }

    pub fn snapshot(&mut self) -> Vec<Reading> {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet),
        );
        self.system
            .processes()
            .iter()
            .map(|(pid, process)| {
                let pid = pid.as_u32();
                let usage = resource_usage(pid);
                let footprint = usage.as_ref().map(|u| u.ri_phys_footprint);
                let ram_bytes = footprint.or_else(|| resident_size(pid));
                Reading {
                    origin: process
                        .exe()
                        .and_then(|path| path.to_str())
                        .map_or(Origin::Unknown, |path| Origin::Mac(path.into())),
                    pid,
                    name: process.name().to_string_lossy().into_owned(),
                    started: usage.as_ref().map(|u| u.ri_proc_start_abstime),
                    cpu_time: usage.as_ref().map(|u| {
                        Duration::from_secs_f64(
                            (u.ri_user_time + u.ri_system_time) as f64 * self.seconds_per_tick,
                        )
                    }),
                    ram_bytes,
                    ram_approximate: footprint.is_none() && ram_bytes.is_some(),
                }
            })
            .collect()
    }
}

// One kernel record ties both counters to the same process incarnation.
// sysinfo's macOS memory reading is resident size, which includes shared pages.
fn resource_usage(pid: u32) -> Option<libc::rusage_info_v2> {
    let mut usage = MaybeUninit::<libc::rusage_info_v2>::uninit();
    // SAFETY: the buffer matches RUSAGE_INFO_V2 and is read only on success.
    unsafe {
        let status =
            libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V2, usage.as_mut_ptr().cast());
        (status == 0).then(|| usage.assume_init())
    }
}

fn resident_size(pid: u32) -> Option<u64> {
    let mut info = MaybeUninit::<libc::proc_taskinfo>::uninit();
    let size = size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: read only after the kernel fills the entire task info record.
    unsafe {
        let written = libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        (written == size).then(|| info.assume_init().pti_resident_size)
    }
}

pub fn logical_cpus() -> std::io::Result<usize> {
    Ok(std::thread::available_parallelism()?.get())
}
