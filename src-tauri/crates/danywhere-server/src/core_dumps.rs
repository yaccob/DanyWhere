//! Disabling core dumps for `danywhere-server` and its helper children.
//!
//! When `serve` starts, before any helper process is spawned:
//! - On Linux, both the soft and hard `RLIMIT_CORE` limits are set to `1`
//!   byte, and `PR_SET_DUMPABLE` is set to `0` for the server process itself.
//!   - Why `1` instead of `0` on Linux: when `/proc/sys/kernel/core_pattern`
//!     begins with `|` (piped handlers such as `apport` or `systemd-coredump`),
//!     the Linux kernel ignores `RLIMIT_CORE = 0` and still pipes process
//!     memory to the handler, whereas `RLIMIT_CORE = 1` triggers the kernel's
//!     recursion guard (`fs/coredump.c`) and aborts before invoking the
//!     handler. For regular-file `core_pattern` targets, the kernel skips
//!     writing any file whenever `RLIMIT_CORE < binfmt->min_coredump`
//!     (`ELF_EXEC_PAGESIZE`, at least 4096 bytes), so `1` writes no core file
//!     either. Child helpers (speech, LLM) inherit `RLIMIT_CORE = {1, 1}`
//!     across `execve` (which resets `PR_SET_DUMPABLE`) and cannot raise the
//!     hard limit without `CAP_SYS_RESOURCE`.
//!   - If the process was started with hard `RLIMIT_CORE = 0` and cannot raise
//!     it (`EPERM`), `disable` logs a warning, leaves `0/0` in place, and still
//!     sets `PR_SET_DUMPABLE = 0` for the server itself so serving still starts
//!     under configurations such as `LimitCORE=0`.
//!   - `PR_SET_DUMPABLE = 0` makes the kernel skip core dumping for the server
//!     process before `core_pattern` is evaluated (covering pipe and Linux 6.16+
//!     socket handlers) and blocks same-user `ptrace` / `/proc/<pid>/mem`.
//!   - Not covered: a socket handler (`core_pattern` beginning with `@`, Linux
//!     6.16+) for a crashing helper. The kernel checks `RLIMIT_CORE` for files
//!     and pipes only, so such a handler still gets the helper's memory.
//! - On macOS (and other non-Linux Unix), both the soft and hard `RLIMIT_CORE`
//!   limits are set to `0`. Child helpers inherit this limit across `execve`
//!   and cannot raise it again without privileges.
//! - On Windows, disabling crash dumps via Windows Error Reporting is not
//!   implemented here and this function is a no-op.

/// Disables core dumps for this process (and, through `RLIMIT_CORE`, for any
/// child processes it spawns afterwards).
pub fn disable() -> Result<(), String> {
    disable_platform()
}

#[cfg(target_os = "linux")]
const TARGET_CORE_LIMIT: libc::rlim_t = 1;

#[cfg(all(unix, not(target_os = "linux")))]
const TARGET_CORE_LIMIT: libc::rlim_t = 0;

#[cfg(unix)]
fn disable_unix_with<S, G, P>(
    mut set_rlimit: S,
    mut get_rlimit: G,
    mut set_dumpable: P,
) -> Result<(), String>
where
    S: FnMut(libc::rlimit) -> Result<(), std::io::Error>,
    G: FnMut() -> Result<libc::rlimit, std::io::Error>,
    P: FnMut() -> Result<(), std::io::Error>,
{
    let target = libc::rlimit {
        rlim_cur: TARGET_CORE_LIMIT,
        rlim_max: TARGET_CORE_LIMIT,
    };
    if let Err(err) = set_rlimit(target) {
        let already_hard_zero = cfg!(target_os = "linux")
            && err.raw_os_error() == Some(libc::EPERM)
            && matches!(
                get_rlimit(),
                Ok(current) if current.rlim_cur == 0 && current.rlim_max == 0
            );
        if already_hard_zero {
            log::warn!(
                "RLIMIT_CORE hard limit is already 0 and cannot be raised to 1; \
                 piped core_pattern handlers may still receive memory from crashing helpers"
            );
        } else {
            return Err(format!(
                "setrlimit(RLIMIT_CORE, {TARGET_CORE_LIMIT}) failed: {err}"
            ));
        }
    }

    set_dumpable().map_err(|err| format!("prctl(PR_SET_DUMPABLE, 0) failed: {err}"))?;
    Ok(())
}

#[cfg(unix)]
fn disable_platform() -> Result<(), String> {
    disable_unix_with(
        |limit| {
            // SAFETY: `limit` is a valid `rlimit` struct passed by pointer to
            // `setrlimit(RLIMIT_CORE, ...)`.
            let rc = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) };
            if rc == 0 {
                Ok(())
            } else {
                Err(std::io::Error::last_os_error())
            }
        },
        || {
            let mut current = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            // SAFETY: `current` is a valid out-pointer for `getrlimit`.
            let rc = unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut current) };
            if rc == 0 {
                Ok(current)
            } else {
                Err(std::io::Error::last_os_error())
            }
        },
        || {
            #[cfg(target_os = "linux")]
            {
                // SAFETY: `PR_SET_DUMPABLE` takes integer arguments only;
                // passing four `c_ulong` zeros matches Linux's 5-argument
                // `prctl(2)` ABI.
                let rc = unsafe {
                    libc::prctl(
                        libc::PR_SET_DUMPABLE,
                        0 as libc::c_ulong,
                        0 as libc::c_ulong,
                        0 as libc::c_ulong,
                        0 as libc::c_ulong,
                    )
                };
                if rc == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                Ok(())
            }
        },
    )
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
    #[cfg(target_os = "linux")]
    const EXPECTED_LIMIT: libc::rlim_t = 1;
    #[cfg(not(target_os = "linux"))]
    const EXPECTED_LIMIT: libc::rlim_t = 0;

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

    fn expected_limit_for_host(host_max: libc::rlim_t) -> libc::rlim_t {
        // SAFETY: `geteuid` has no preconditions.
        if host_max == 0 && unsafe { libc::geteuid() } != 0 {
            0
        } else {
            EXPECTED_LIMIT
        }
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

    fn spawn_and_wait(mut cmd: Command, name: &str) {
        let mut child = cmd.spawn().unwrap_or_else(|e| panic!("spawn {name}: {e}"));
        let deadline = Instant::now() + CHILD_TIMEOUT;
        let status = loop {
            if let Some(status) = child
                .try_wait()
                .unwrap_or_else(|e| panic!("wait for {name}: {e}"))
            {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{name} did not finish within {CHILD_TIMEOUT:?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(status.success(), "{name} failed: {status}");
    }

    fn configure_start_limit(cmd: &mut Command, target_cur: libc::rlim_t, zero_max: bool) {
        // SAFETY: `getrlimit` and `setrlimit` are async-signal-safe and
        // `last_os_error` performs no allocation.
        unsafe {
            cmd.pre_exec(move || {
                let mut limit = libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                };
                if libc::getrlimit(libc::RLIMIT_CORE, &mut limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if zero_max {
                    limit.rlim_cur = 0;
                    limit.rlim_max = 0;
                } else {
                    limit.rlim_cur = if limit.rlim_max == libc::RLIM_INFINITY {
                        target_cur
                    } else {
                        limit.rlim_max.min(target_cur)
                    };
                }
                if libc::setrlimit(libc::RLIMIT_CORE, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    fn assert_disabled_and_idempotent(expected: libc::rlim_t) {
        #[cfg(target_os = "linux")]
        assert_eq!(dumpable(), 1, "precondition: expected PR_GET_DUMPABLE == 1");

        disable().expect("first disable() call succeeds");

        let after = core_rlimit();
        assert_eq!(after.rlim_cur, expected, "unexpected soft RLIMIT_CORE");
        assert_eq!(after.rlim_max, expected, "unexpected hard RLIMIT_CORE");
        #[cfg(target_os = "linux")]
        assert_eq!(dumpable(), 0);

        // Raising the soft limit above the locked hard limit must fail.
        let raised = libc::rlimit {
            rlim_cur: expected + 1024,
            rlim_max: expected,
        };
        // SAFETY: `raised` is a valid pointer for `setrlimit`.
        let rc = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &raised) };
        assert_ne!(
            rc, 0,
            "raising soft limit above hard limit {expected} must fail"
        );
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::EINVAL)
        );

        // Calling disable() again must still succeed and keep the same limits.
        disable().expect("second disable() call succeeds");
        let after_second = core_rlimit();
        assert_eq!(after_second.rlim_cur, expected);
        assert_eq!(after_second.rlim_max, expected);
    }

    #[test]
    #[ignore]
    fn disable_child() {
        let before = core_rlimit();
        let expected = expected_limit_for_host(before.rlim_max);
        assert_disabled_and_idempotent(expected);
    }

    #[test]
    #[ignore]
    fn disable_from_soft_zero_child() {
        let before = core_rlimit();
        assert_eq!(before.rlim_cur, 0, "precondition: expected soft limit 0");
        let expected = expected_limit_for_host(before.rlim_max);
        assert_disabled_and_idempotent(expected);
    }

    #[test]
    #[ignore]
    fn disable_from_hard_zero_child() {
        let before = core_rlimit();
        assert_eq!(before.rlim_cur, 0);
        assert_eq!(before.rlim_max, 0);
        #[cfg(target_os = "linux")]
        assert_eq!(dumpable(), 1, "precondition: expected PR_GET_DUMPABLE == 1");

        disable().expect("disable() must still succeed when hard RLIMIT_CORE is 0");

        let after = core_rlimit();
        #[cfg(target_os = "linux")]
        {
            assert_eq!(dumpable(), 0);
            // SAFETY: `geteuid` has no preconditions.
            if unsafe { libc::geteuid() } == 0 {
                assert!(
                    (after.rlim_cur == 1 && after.rlim_max == 1)
                        || (after.rlim_cur == 0 && after.rlim_max == 0),
                    "unexpected limits after disable() as root: {after:?}"
                );
            } else {
                assert_eq!(after.rlim_cur, 0);
                assert_eq!(after.rlim_max, 0);
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert_eq!(after.rlim_cur, 0);
            assert_eq!(after.rlim_max, 0);
        }

        disable().expect("second disable() call succeeds");
    }

    #[test]
    fn disable_locks_core_limit_and_is_idempotent() {
        let mut cmd = Command::new(std::env::current_exe().expect("test binary"));
        cmd.args([
            "core_dumps::tests::disable_child",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        configure_start_limit(&mut cmd, NON_ZERO_LIMIT, false);
        spawn_and_wait(cmd, "disable_child");
    }

    #[test]
    fn disable_from_soft_zero_sets_platform_limit() {
        let mut cmd = Command::new(std::env::current_exe().expect("test binary"));
        cmd.args([
            "core_dumps::tests::disable_from_soft_zero_child",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        configure_start_limit(&mut cmd, 0, false);
        spawn_and_wait(cmd, "disable_from_soft_zero_child");
    }

    #[test]
    fn disable_succeeds_when_hard_limit_is_already_zero() {
        let mut cmd = Command::new(std::env::current_exe().expect("test binary"));
        cmd.args([
            "core_dumps::tests::disable_from_hard_zero_child",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        configure_start_limit(&mut cmd, 0, true);
        spawn_and_wait(cmd, "disable_from_hard_zero_child");
    }

    #[test]
    fn disable_unix_with_sets_target_limit_and_dumpable() {
        let mut seen_limit = None;
        let mut dumpable_called = false;
        let res = disable_unix_with(
            |limit| {
                seen_limit = Some((limit.rlim_cur, limit.rlim_max));
                Ok(())
            },
            || unreachable!("getrlimit is only called on setrlimit error"),
            || {
                dumpable_called = true;
                Ok(())
            },
        );
        assert!(res.is_ok(), "{res:?}");
        assert_eq!(seen_limit, Some((TARGET_CORE_LIMIT, TARGET_CORE_LIMIT)));
        assert!(dumpable_called);
    }

    #[test]
    fn disable_unix_with_handles_eperm_when_hard_limit_is_already_zero() {
        let mut dumpable_called = false;
        let res = disable_unix_with(
            |_| Err(std::io::Error::from_raw_os_error(libc::EPERM)),
            || {
                Ok(libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                })
            },
            || {
                dumpable_called = true;
                Ok(())
            },
        );
        #[cfg(target_os = "linux")]
        {
            assert!(res.is_ok(), "{res:?}");
            assert!(dumpable_called);
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert!(res.is_err(), "{res:?}");
            assert!(!dumpable_called);
        }
    }

    #[test]
    fn disable_unix_with_fails_closed_on_eperm_when_limit_is_non_zero() {
        let mut dumpable_called = false;
        let res = disable_unix_with(
            |_| Err(std::io::Error::from_raw_os_error(libc::EPERM)),
            || {
                Ok(libc::rlimit {
                    rlim_cur: 65536,
                    rlim_max: 65536,
                })
            },
            || {
                dumpable_called = true;
                Ok(())
            },
        );
        assert!(res.is_err(), "{res:?}");
        assert!(!dumpable_called);
    }

    #[test]
    fn disable_unix_with_fails_closed_on_prctl_error() {
        let res = disable_unix_with(
            |_| Ok(()),
            || unreachable!(),
            || Err(std::io::Error::from_raw_os_error(libc::EPERM)),
        );
        assert!(res.is_err(), "{res:?}");
    }
}
