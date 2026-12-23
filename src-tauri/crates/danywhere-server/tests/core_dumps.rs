//! Integration tests that start the compiled `danywhere-server` binary and
//! check that it disables core dumps for itself and its spawned helper
//! children on Linux and macOS.

#![cfg(unix)]

use std::os::unix::process::CommandExt;
#[cfg(target_os = "linux")]
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use danywhere_server::access::key_sha256;

const CHILD_TIMEOUT: Duration = Duration::from_secs(15);
const NON_ZERO_LIMIT: libc::rlim_t = 64 * 1024;

#[cfg(target_os = "linux")]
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
fn expected_linux_limit_for_host(host_max: libc::rlim_t) -> &'static str {
    // SAFETY: `geteuid` has no preconditions.
    if host_max == 0 && unsafe { libc::geteuid() } != 0 {
        "0"
    } else {
        "1"
    }
}

fn wait_with_timeout(child: &mut Child, limit: Duration) -> ExitStatus {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().expect("wait for danywhere-server") {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("danywhere-server did not finish within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn with_core_limit(cmd: &mut Command, target_cur: libc::rlim_t, zero_max: bool) {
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

fn write_probe_helper(path: &Path) {
    let script = r#"#!/bin/sh
set -u
soft=$(ulimit -S -c)
hard=$(ulimit -H -c)
if (ulimit -S -c 1) 2>/dev/null; then
  raised=yes
else
  raised=no
fi
printf 'child_soft=%s\nchild_hard=%s\nchild_raised=%s\n' "$soft" "$hard" "$raised" > "$DANYWHERE_PROBE_REPORT"
if [ -r /proc/self/limits ]; then
  awk '/^Max core file size/ { print "proc_child_soft=" $5; print "proc_child_hard=" $6 }' /proc/self/limits >> "$DANYWHERE_PROBE_REPORT"
fi
if [ -r "/proc/$PPID/limits" ]; then
  awk '/^Max core file size/ { print "proc_parent_soft=" $5; print "proc_parent_hard=" $6 }' "/proc/$PPID/limits" >> "$DANYWHERE_PROBE_REPORT"
fi
if [ -e "/proc/$PPID/maps" ]; then
  if head -c 1 "/proc/$PPID/maps" >/dev/null 2>&1; then
    echo "parent_maps_readable=yes" >> "$DANYWHERE_PROBE_REPORT"
  else
    echo "parent_maps_readable=no" >> "$DANYWHERE_PROBE_REPORT"
  fi
fi
exit 1
"#;
    danywhere_core::test_program::write(path, script);
}

fn write_config(dir: &Path, helper: &Path) -> PathBuf {
    std::fs::write(dir.join("parakeet-ultra-Q8_0.gguf"), b"").expect("model file");
    let config = dir.join("config.toml");
    std::fs::write(
        &config,
        format!(
            r#"
            [[access]]
            name = "anna"
            key_sha256 = "{}"

            [helper]
            program = '{}'

            [models]
            dir = '{}'

            [[speech]]
            model = "parakeet-ultra"
            "#,
            key_sha256("annas-key"),
            helper.display(),
            dir.display(),
        ),
    )
    .expect("config file");
    config
}

fn field<'a>(text: &'a str, key: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("missing `{key}=` in:\n{text}"))
}

#[test]
fn the_server_binary_and_its_helper_lock_core_limit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let helper = dir.path().join("probe-helper");
    write_probe_helper(&helper);
    let config = write_config(dir.path(), &helper);
    let report = dir.path().join("probe.txt");
    #[cfg(target_os = "linux")]
    let expected_linux = expected_linux_limit_for_host(core_rlimit().rlim_max);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_danywhere-server"));
    cmd.args([
        "--config",
        config.to_str().expect("utf-8 config path"),
        "--listen",
        "127.0.0.1:0",
    ])
    .env("DANYWHERE_PROBE_REPORT", &report)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    with_core_limit(&mut cmd, NON_ZERO_LIMIT, false);

    let mut child = cmd.spawn().expect("spawn danywhere-server");
    let status = wait_with_timeout(&mut child, CHILD_TIMEOUT);
    assert!(
        !status.success(),
        "probe helper exited 1 so serve should stop before listening"
    );

    let text = std::fs::read_to_string(&report)
        .expect("probe report missing: danywhere-server did not start its helper");
    // `ulimit -c` reports 512-byte blocks (0 for both 0 and 1 byte); exact byte
    // limits on Linux are verified via `/proc/*/limits` below.
    assert_eq!(field(&text, "child_soft"), "0", "{text}");
    assert_eq!(field(&text, "child_hard"), "0", "{text}");
    assert_eq!(field(&text, "child_raised"), "no", "{text}");

    #[cfg(target_os = "linux")]
    {
        assert_eq!(field(&text, "proc_child_soft"), expected_linux, "{text}");
        assert_eq!(field(&text, "proc_child_hard"), expected_linux, "{text}");
        assert_eq!(field(&text, "proc_parent_soft"), expected_linux, "{text}");
        assert_eq!(field(&text, "proc_parent_hard"), expected_linux, "{text}");
        // SAFETY: `geteuid` has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(
                field(&text, "parent_maps_readable"),
                "no",
                "PR_SET_DUMPABLE=0 should make /proc/<server>/maps unreadable:\n{text}"
            );
        }
    }
}

#[test]
fn the_server_binary_raises_soft_zero_to_one_on_linux() {
    let dir = tempfile::tempdir().expect("tempdir");
    let helper = dir.path().join("probe-helper");
    write_probe_helper(&helper);
    let config = write_config(dir.path(), &helper);
    let report = dir.path().join("probe.txt");
    #[cfg(target_os = "linux")]
    let expected_linux = expected_linux_limit_for_host(core_rlimit().rlim_max);

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_danywhere-server"));
    cmd.args([
        "--config",
        config.to_str().expect("utf-8 config path"),
        "--listen",
        "127.0.0.1:0",
    ])
    .env("DANYWHERE_PROBE_REPORT", &report)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    // Simulates Ubuntu's default `soft = 0, hard = unlimited` (or whatever hard
    // limit the machine has).
    with_core_limit(&mut cmd, 0, false);

    let mut child = cmd.spawn().expect("spawn danywhere-server");
    let status = wait_with_timeout(&mut child, CHILD_TIMEOUT);
    assert!(
        !status.success(),
        "probe helper exited 1 so serve should stop before listening"
    );

    let text = std::fs::read_to_string(&report)
        .expect("probe report missing: danywhere-server did not start its helper");
    assert_eq!(field(&text, "child_soft"), "0", "{text}");
    assert_eq!(field(&text, "child_hard"), "0", "{text}");
    assert_eq!(field(&text, "child_raised"), "no", "{text}");

    #[cfg(target_os = "linux")]
    {
        assert_eq!(field(&text, "proc_child_soft"), expected_linux, "{text}");
        assert_eq!(field(&text, "proc_child_hard"), expected_linux, "{text}");
        assert_eq!(field(&text, "proc_parent_soft"), expected_linux, "{text}");
        assert_eq!(field(&text, "proc_parent_hard"), expected_linux, "{text}");
    }
}

#[test]
fn the_server_binary_starts_when_core_limit_is_already_zero() {
    let dir = tempfile::tempdir().expect("tempdir");
    let helper = dir.path().join("probe-helper");
    write_probe_helper(&helper);
    let config = write_config(dir.path(), &helper);
    let report = dir.path().join("probe.txt");

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_danywhere-server"));
    cmd.args([
        "--config",
        config.to_str().expect("utf-8 config path"),
        "--listen",
        "127.0.0.1:0",
    ])
    .env("DANYWHERE_PROBE_REPORT", &report)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    with_core_limit(&mut cmd, 0, true);

    let mut child = cmd.spawn().expect("spawn danywhere-server");
    let status = wait_with_timeout(&mut child, CHILD_TIMEOUT);
    assert!(
        !status.success(),
        "probe helper exited 1 so serve should stop before listening"
    );

    let text = std::fs::read_to_string(&report)
        .expect("probe report missing: danywhere-server failed before starting its helper");
    assert_eq!(field(&text, "child_soft"), "0", "{text}");
    assert_eq!(field(&text, "child_hard"), "0", "{text}");

    #[cfg(target_os = "linux")]
    {
        let parent_soft = field(&text, "proc_parent_soft");
        let parent_hard = field(&text, "proc_parent_hard");
        assert_eq!(parent_soft, parent_hard, "{text}");
        assert_eq!(field(&text, "proc_child_soft"), parent_soft, "{text}");
        assert_eq!(field(&text, "proc_child_hard"), parent_hard, "{text}");
        // SAFETY: `geteuid` has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(parent_soft, "0", "{text}");
            assert_eq!(
                field(&text, "parent_maps_readable"),
                "no",
                "PR_SET_DUMPABLE=0 should still be applied when RLIMIT_CORE is already 0:\n{text}"
            );
        } else {
            assert!(
                parent_soft == "0" || parent_soft == "1",
                "unexpected limit as root:\n{text}"
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn abort_helper_child() {
    // SAFETY: `abort` immediately terminates this dedicated child with SIGABRT.
    unsafe { libc::abort() }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn crash_observer_helper() {
    let report =
        PathBuf::from(std::env::var_os("DANYWHERE_CRASH_REPORT").expect("DANYWHERE_CRASH_REPORT"));
    let cwd = tempfile::tempdir().expect("crash cwd");
    let limit = core_rlimit();

    let exe = std::env::current_exe().expect("test binary");
    let mut cmd = Command::new(&exe);
    cmd.args(["abort_helper_child", "--exact", "--ignored", "--nocapture"])
        .current_dir(cwd.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().expect("spawn abort_helper_child");
    let status = wait_with_timeout(&mut child, CHILD_TIMEOUT);

    let cwd_files = std::fs::read_dir(cwd.path())
        .expect("read crash cwd")
        .count();
    let out = format!(
        "cur={}\nmax={}\nsignal={}\ncoredumped={}\ncwd_files={}\n",
        limit.rlim_cur,
        limit.rlim_max,
        status.signal().map(|s| s.to_string()).unwrap_or_default(),
        if status.core_dumped() { "yes" } else { "no" },
        cwd_files,
    );
    std::fs::write(&report, out).expect("write crash report");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
#[test]
fn the_servers_crashing_helper_does_not_dump_core() {
    let dir = tempfile::tempdir().expect("tempdir");
    let helper = dir.path().join("crash-helper");
    let wrapper = "#!/bin/sh\nexec \"$DANYWHERE_TEST_BIN\" \
        crash_observer_helper --exact --ignored --nocapture\n";
    danywhere_core::test_program::write(&helper, wrapper);
    let config = write_config(dir.path(), &helper);
    let report = dir.path().join("crash.txt");
    let host_max = core_rlimit().rlim_max;
    let expected_linux = expected_linux_limit_for_host(host_max);

    let exe = std::env::current_exe().expect("test binary");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_danywhere-server"));
    cmd.args([
        "--config",
        config.to_str().expect("utf-8 config path"),
        "--listen",
        "127.0.0.1:0",
    ])
    .env("DANYWHERE_TEST_BIN", &exe)
    .env("DANYWHERE_CRASH_REPORT", &report)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    with_core_limit(&mut cmd, 0, false);

    let mut child = cmd.spawn().expect("spawn danywhere-server");
    let status = wait_with_timeout(&mut child, CHILD_TIMEOUT);
    assert!(
        !status.success(),
        "crash observer exited 1 so serve should stop before listening"
    );

    let text = std::fs::read_to_string(&report)
        .expect("crash report missing: danywhere-server did not start its helper");
    assert_eq!(field(&text, "signal"), libc::SIGABRT.to_string(), "{text}");
    assert_eq!(field(&text, "cwd_files"), "0", "{text}");
    if expected_linux == "1" {
        assert_eq!(
            field(&text, "coredumped"),
            "no",
            "crashing helper triggered a core dump (piped core_pattern handler invoked?):\n{text}"
        );
    }
    assert_eq!(field(&text, "cur"), expected_linux, "{text}");
    assert_eq!(field(&text, "max"), expected_linux, "{text}");
}
