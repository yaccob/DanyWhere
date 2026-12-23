//! Disabling core dumps for `danywhere-server` and its helper children.
//!
//! When `serve` starts, before any helper process is spawned:
//! - On Linux and macOS (`cfg(unix)`), both the soft and hard `RLIMIT_CORE`
//!   limits are set to 0. Child processes (the speech and LLM helpers) inherit
//!   this limit across `execve` and cannot raise it again without privileges.
//! - On Linux, `PR_SET_DUMPABLE` is additionally set to 0 for the server
//!   process itself so the kernel skips core dumping entirely (including piped
//!   `core_pattern` handlers such as `systemd-coredump` or `apport`) and
//!   disallows same-user `ptrace` / `/proc/<pid>/mem` access. `execve` resets
//!   the dumpable flag in child helpers: `RLIMIT_CORE` keeps them from writing
//!   a core file, but a piped handler still gets a crashing helper's memory and
//!   decides for itself (`apport` keeps it, `systemd-coredump` heeds the limit).
//! - On Windows, disabling crash dumps via Windows Error Reporting is not
//!   implemented here and this function is a no-op.

/// Disables core dumps for this process (and, through `RLIMIT_CORE`, for any
/// child processes it spawns afterwards).
pub fn disable() -> Result<(), String> {
    disable_platform()
}

#[cfg(unix)]
fn disable_platform() -> Result<(), String> {
    let zero = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `zero` is a valid `rlimit` struct passed by pointer to
    // `setrlimit(RLIMIT_CORE, ...)`.
    let rc = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &zero) };
    if rc != 0 {
        return Err(format!(
            "setrlimit(RLIMIT_CORE, 0) failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    #[cfg(target_os = "linux")]
    {
        // SAFETY: `PR_SET_DUMPABLE` takes integer arguments only; passing four
        // `c_ulong` zeros matches Linux's 5-argument `prctl(2)` ABI.
        let rc = unsafe {
            libc::prctl(
                libc::PR_SET_DUMPABLE,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        };
        if rc != 0 {
            return Err(format!(
                "prctl(PR_SET_DUMPABLE, 0) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
    }

    Ok(())
}

#[cfg(not(unix))]
fn disable_platform() -> Result<(), String> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::Command;
    use std::time::{Duration, Instant};

    const CHILD_TIMEOUT: Duration = Duration::from_secs(15);
    const NON_ZERO_LIMIT: libc::rlim_t = 64 * 1024;

    fn core_rlimit() -> libc::rlimit {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `limit` is a valid out-pointer for `getrlimit`.
        let rc = unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limit) };
        assert_eq!(
            rc,
            0,
            "getrlimit(RLIMIT_CORE): {}",
            std::io::Error::last_os_error()
        );
        limit
    }

    #[cfg(target_os = "linux")]
    fn dumpable() -> i32 {
        // SAFETY: `PR_GET_DUMPABLE` takes no pointers and returns the
        // process's dumpable state or -1 on error.
        let value = unsafe {
            libc::prctl(
                libc::PR_GET_DUMPABLE,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        };
        assert!(
            value >= 0,
            "prctl(PR_GET_DUMPABLE): {}",
            std::io::Error::last_os_error()
        );
        value
    }

    #[test]
    #[ignore]
    fn disable_child() {
        let before = core_rlimit();
        assert!(
            before.rlim_cur > 0 && before.rlim_max > 0,
            "precondition: expected non-zero RLIMIT_CORE, got {before:?}"
        );
        #[cfg(target_os = "linux")]
        assert_eq!(dumpable(), 1, "precondition: expected PR_GET_DUMPABLE == 1");

        disable().expect("first disable() call succeeds");

        let after = core_rlimit();
        assert_eq!(after.rlim_cur, 0);
        assert_eq!(after.rlim_max, 0);
        #[cfg(target_os = "linux")]
        assert_eq!(dumpable(), 0);

        // Raising the soft limit back up must fail because the hard limit is 0.
        let raised = libc::rlimit {
            rlim_cur: 1024,
            rlim_max: 0,
        };
        // SAFETY: `raised` is a valid pointer for `setrlimit`.
        let rc = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &raised) };
        assert_ne!(rc, 0, "raising soft limit above hard limit 0 must fail");
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::EINVAL)
        );

        // Calling disable() again when limits are already 0 must still succeed.
        disable().expect("second disable() call succeeds");
    }

    #[test]
    fn disable_lowers_core_limit_to_zero_and_is_idempotent() {
        let mut cmd = Command::new(std::env::current_exe().expect("test binary"));
        cmd.args([
            "core_dumps::tests::disable_child",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        // SAFETY: `getrlimit` and `setrlimit` are async-signal-safe and
        // `from_raw_os_error` performs no allocation.
        unsafe {
            cmd.pre_exec(|| {
                let mut limit = libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                };
                if libc::getrlimit(libc::RLIMIT_CORE, &mut limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if limit.rlim_max == 0 {
                    return Err(std::io::Error::from_raw_os_error(libc::EPERM));
                }
                limit.rlim_cur = if limit.rlim_max == libc::RLIM_INFINITY {
                    NON_ZERO_LIMIT
                } else {
                    limit.rlim_max.min(NON_ZERO_LIMIT)
                };
                if libc::setrlimit(libc::RLIMIT_CORE, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }

        let mut child = cmd.spawn().expect("spawn disable_child");
        let deadline = Instant::now() + CHILD_TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait().expect("wait for disable_child") {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("disable_child did not finish within {CHILD_TIMEOUT:?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(status.success(), "disable_child failed: {status}");
    }
}
