//! DanyWhere: the time since the system started, for History's own clock
//! (`danywhere_core::history_keep::Uptime`), which judges an entry's age
//! without trusting a clock somebody may set.
//!
//! Each system's reading counts the time it slept: Linux `CLOCK_BOOTTIME`,
//! macOS `CLOCK_MONOTONIC` (which, unlike `CLOCK_UPTIME_RAW`, goes on
//! while it sleeps), Windows `GetTickCount64`. A reading that missed a sleep
//! would only make History keep an entry longer, never delete it sooner.

use std::time::Duration;

use danywhere_core::history_keep::Uptime;

/// The system's own reading.
pub struct SystemUptime;

impl Uptime for SystemUptime {
    fn since_boot(&self) -> Option<Duration> {
        since_boot()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn since_boot() -> Option<Duration> {
    #[cfg(target_os = "linux")]
    const CLOCK: libc::clockid_t = libc::CLOCK_BOOTTIME;
    #[cfg(target_os = "macos")]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC;
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is a valid timespec to write into.
    let read = unsafe { libc::clock_gettime(CLOCK, &mut now) };
    if read != 0 || now.tv_sec < 0 {
        return None;
    }
    Some(Duration::new(
        u64::try_from(now.tv_sec).ok()?,
        u32::try_from(now.tv_nsec).unwrap_or(0),
    ))
}

#[cfg(windows)]
fn since_boot() -> Option<Duration> {
    // SAFETY: no arguments; it reads a counter of the system's.
    let millis = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    Some(Duration::from_millis(millis))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn since_boot() -> Option<Duration> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_s_uptime_is_read_and_runs_forward() {
        let first = SystemUptime.since_boot().expect("readable here");
        std::thread::sleep(Duration::from_millis(20));
        let second = SystemUptime.since_boot().unwrap();
        assert!(first > Duration::ZERO);
        assert!(
            second >= first + Duration::from_millis(15),
            "{first:?} {second:?}"
        );
    }
}
