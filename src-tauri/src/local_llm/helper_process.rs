//! DanyWhere: one short run of the Sharplight helper that answers with a
//! line on its standard output and exits, such as `--plan-fit` ([`super::fit`])
//! and `--recommend` ([`super::recommend`]). The helper gets its own storage
//! (`SHARPLIGHT_HOME`), no console window on Windows, and is ended when it
//! takes longer than its time limit.

use super::server;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How often a running helper is checked for its end.
const POLL: Duration = Duration::from_millis(50);

/// Runs `helper` with `args` and returns its standard output once it exits
/// successfully. `what` names the answer in errors ("plan",
/// "recommendation"). An error when it doesn't start, takes longer than
/// `time_limit` (it is then killed) or exits with a failure (with the start
/// of what it said on its standard error).
pub fn run(
    helper: &Path,
    args: &[String],
    sharplight_home: &Path,
    time_limit: Duration,
    what: &str,
) -> Result<String, String> {
    let mut command = Command::new(helper);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A run that loads no model still answers without its storage.
    let _ = server::apply_environment(&mut command, sharplight_home);
    without_console_window(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| format!("The helper did not start: {error}"))?;
    // The answer is one line; read both pipes on their own threads, so a
    // chatty helper never blocks on a full pipe.
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(pipe) = stdout.as_mut() {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });
    let err = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(pipe) = stderr.as_mut() {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < time_limit => std::thread::sleep(POLL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "The helper did not answer within {} s",
                    time_limit.as_secs_f32()
                ));
            }
            Err(error) => return Err(format!("The helper's {what} failed: {error}")),
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    if !status.success() {
        let said: String = stderr.trim().chars().take(300).collect();
        return Err(format!("The helper's {what} ended with {status}: {said}"));
    }
    Ok(stdout)
}

/// The helper is a console program: on Windows it would open a console
/// window of its own.
#[cfg(windows)]
fn without_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Elsewhere a program started without a terminal opens no window.
#[cfg(not(windows))]
fn without_console_window(_command: &mut Command) {}
