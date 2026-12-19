//! DanyWhere, macOS: how DanyWhere starts again after an update, in place
//! of Tauri's restart.
//!
//! Tauri 2.12.7 (`tauri::process::restart`, `restart_macos_app`) runs
//! `/usr/bin/open -n -g <bundle>` while the old process still runs and ends
//! it as soon as `open` answers 0. On a Mac with a signed-in screen and on
//! GitHub's runner the new version then didn't come back at all: no
//! process, no line in the log, no crash report. A restart from the main
//! thread (the install at the start) skips `RunEvent::Exit`, so the old
//! process's single-instance socket still listens while the new one starts,
//! which then, as the plugin's code reads, hands its start to the old one
//! and ends at once (its `exit(0)`, before the log is set up); no run has
//! shown that yet. A restart through `RunEvent::Exit`
//! takes the socket away first; why the new process didn't come there
//! either nothing on the Mac said.
//!
//! So a small program of the system's shell, started before this process
//! ends and in a process group of its own, does it after it ended, as
//! Sparkle's relauncher does: it waits until this process is gone, starts
//! the bundle through LaunchServices as Tauri did (so launchd owns the new
//! process), looks whether a process of that name runs and still runs a
//! moment later, and where none does starts the program directly. What it
//! did goes into a note in the log folder ([`NOTE_FILE`]), which the next
//! start writes into the log and removes ([`tell_at_start`]), so a restart
//! that failed says why.
//!
//! On a Mac with a signed-in screen this relauncher's `open -n -g` brought
//! the new version back at once in both ways (installed at once, and by
//! the next start), the old process having ended a tenth of a second
//! before; the direct start wasn't needed. That fits `open` while the old
//! process still runs as the cause, but no run watched what became of the
//! process Tauri's `open` started, so it isn't proven.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The relauncher's note, in the log folder.
pub(crate) const NOTE_FILE: &str = "restart-after-update.txt";

/// How long the relauncher waits for the old process to end before it
/// starts the new version all the same: the starters' wait the restart of
/// a replaced package gives up well before
/// (`danywhere_core::updates::replaced::STARTERS_WAIT`).
pub(crate) const OLD_ENDS_WITHIN: Duration = danywhere_core::updates::replaced::STARTERS_WAIT;

/// How long the relauncher waits for a process LaunchServices started.
pub(crate) const NEW_RUNS_WITHIN: Duration = Duration::from_secs(15);

/// How long that process has to keep running to count as started: the
/// single-instance plugin ends a start it hands on within a moment.
pub(crate) const NEW_STAYS: Duration = Duration::from_secs(3);

/// The relauncher, for `/bin/sh -c`. Its arguments: the old process's id,
/// the bundle, the program's name in `Contents/MacOS`, the note, the
/// `open` to run, the three times in tenths of a second, the word to stop
/// (a file; empty for none), then the app's own arguments. Where the word
/// to stop comes (the person quit while a restart for a replaced package
/// was under way, or the restart was given up), it starts nothing, and
/// removes it: at once also while the old process still runs, which then
/// takes as long as its Quit needs. Only a process of this user counts as
/// the new one: another signed-in user's DanyWhere has the same name. A
/// note that can't be written (no log folder) starts the new version all
/// the same, its lines going nowhere.
const SCRIPT: &str = r#"pid=$1; bundle=$2; exe=$3; note=$4; open=$5; ends=$6; runs=$7; stays=$8; stop=$9
shift 9
say() { printf '%s\n' "$*" >>"$note"; }
stopped() {
  [ -n "$stop" ] && [ -e "$stop" ] || return 1
  rm -f "$stop"
  say "the app was quit, or its restart given up; nothing started"
}
others() { pgrep -x -U "$(id -u)" "$exe" | grep -vx "$pid"; }
# A note that can't be kept is no reason to start nothing: `true`, never
# the special builtin `:`, whose failed redirection would end the shell.
true 2>/dev/null >"$note" || note=/dev/null
n=0
while kill -0 "$pid" 2>/dev/null; do
  stopped && exit 0
  if [ "$n" -ge "$ends" ]; then
    say "the old process $pid still runs after $n tenths of a second; starting the new version all the same"
    break
  fi
  sleep 0.1
  n=$((n + 1))
done
[ "$n" -lt "$ends" ] && say "the old process $pid ended after $n tenths of a second"
stopped && exit 0
if said=$("$open" -n -g "$bundle" --args "$@" 2>&1); then
  say "LaunchServices (open -n -g) answered 0"
  n=0
  while [ "$n" -lt "$runs" ]; do
    if new=$(others); then
      first=$(printf '%s\n' "$new" | head -n 1)
      say "$exe runs as pid $first after $n tenths of a second"
      sleep "$((stays / 10)).$((stays % 10))"
      kill -0 "$first" 2>/dev/null && exit 0
      say "pid $first ended within $stays tenths of a second"
      break
    fi
    sleep 0.1
    n=$((n + 1))
  done
  [ "$n" -ge "$runs" ] && say "no $exe ran within $runs tenths of a second"
else
  say "LaunchServices (open -n -g) failed: $said"
fi
stopped && exit 0
say "starting $exe directly"
# `command`: a note that can't be opened now (its folder went meanwhile)
# doesn't end the shell, as the special builtin `exec`'s failed redirection
# would; the program starts without it then.
command exec "$bundle/Contents/MacOS/$exe" "$@" </dev/null >/dev/null 2>>"$note"
exec "$bundle/Contents/MacOS/$exe" "$@" </dev/null >/dev/null 2>/dev/null
"#;

/// One restart: what the relauncher is handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Relaunch {
    pub(crate) old_pid: u32,
    pub(crate) bundle: PathBuf,
    pub(crate) executable: String,
    pub(crate) args: Vec<OsString>,
    pub(crate) note: PathBuf,
    pub(crate) open: PathBuf,
    pub(crate) old_ends_within: Duration,
    pub(crate) new_runs_within: Duration,
    pub(crate) new_stays: Duration,
    /// The word to stop: a file whose presence starts nothing, found while
    /// the relauncher waits for the old process or before it starts the
    /// new one.
    pub(crate) stop: Option<PathBuf>,
}

impl Relaunch {
    /// The restart of the program `binary` (this process's, as Tauri
    /// cached it at the start) with the arguments it was started with;
    /// `None` where it doesn't lie in an app bundle.
    pub(crate) fn of(
        old_pid: u32,
        binary: &Path,
        args: Vec<OsString>,
        note: PathBuf,
    ) -> Option<Self> {
        let (bundle, executable) = bundle_of(binary)?;
        Some(Self {
            old_pid,
            bundle,
            executable,
            args,
            note,
            open: PathBuf::from("/usr/bin/open"),
            old_ends_within: OLD_ENDS_WITHIN,
            new_runs_within: NEW_RUNS_WITHIN,
            new_stays: NEW_STAYS,
            stop: None,
        })
    }

    /// The relauncher's command: nothing of this process's standard
    /// streams, and a process group of its own, so that nothing that ends
    /// this process or its group ends it.
    pub(crate) fn command(&self) -> Command {
        use std::os::unix::process::CommandExt as _;
        let tenths = |time: Duration| (time.as_millis() / 100).to_string();
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(SCRIPT)
            .arg("danywhere-relaunch")
            .arg(self.old_pid.to_string())
            .arg(&self.bundle)
            .arg(&self.executable)
            .arg(&self.note)
            .arg(&self.open)
            .arg(tenths(self.old_ends_within))
            .arg(tenths(self.new_runs_within))
            .arg(tenths(self.new_stays))
            .arg(self.stop.as_deref().unwrap_or(Path::new("")))
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        command
    }
}

/// `<bundle>.app/Contents/MacOS/<name>` as the bundle and the name, as
/// Tauri reads it; `None` for a program outside a bundle.
pub(crate) fn bundle_of(binary: &Path) -> Option<(PathBuf, String)> {
    let name = binary.file_name()?.to_str()?.to_owned();
    let macos = binary.parent()?;
    if macos.file_name()? != "MacOS" {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name()? != "Contents" {
        return None;
    }
    Some((contents.parent()?.to_path_buf(), name))
}

/// Starts the relauncher for this process; false where it can't (a
/// program outside a bundle, a failed spawn): the update's restart then
/// restarts as Tauri does.
#[cfg(target_os = "macos")]
pub(crate) fn after_this_process(app: &tauri::AppHandle) -> bool {
    after_this_process_with(app, &[], None)
}

/// [`after_this_process`], the new process started with `extra` beside
/// the arguments this one was started with (`--start-hidden` after a
/// replaced package, `app_ports::package_replaced`), each once, and
/// nothing started where `stop` lies while the relauncher waits for this
/// process or before it starts the new one. False where the relauncher
/// doesn't start; what follows is the caller's: the update's restart
/// restarts as Tauri does, a replaced package's restart is given up.
#[cfg(target_os = "macos")]
pub(crate) fn after_this_process_with(
    app: &tauri::AppHandle,
    extra: &[&str],
    stop: Option<PathBuf>,
) -> bool {
    use tauri::Manager as _;
    let env = app.env();
    let binary = match tauri::process::current_binary(&env) {
        Ok(binary) => binary,
        Err(error) => {
            log::warn!("Updates: the program's path isn't known ({error}); no relauncher");
            return false;
        }
    };
    let note = match app.state::<danywhere_core::app_paths::AppPaths>().log_dir() {
        Ok(dir) => dir.join(NOTE_FILE),
        Err(_) => std::env::temp_dir().join(NOTE_FILE),
    };
    let mut args: Vec<OsString> = env.args_os.iter().skip(1).cloned().collect();
    for extra in extra {
        if !args.iter().any(|arg| arg == extra) {
            args.push(OsString::from(extra));
        }
    }
    let Some(mut relaunch) = Relaunch::of(std::process::id(), &binary, args, note) else {
        log::warn!("Updates: the program lies in no app bundle; no relauncher");
        return false;
    };
    relaunch.stop = stop;
    match relaunch.command().spawn() {
        Ok(_) => {
            log::info!(
                "Updates: DanyWhere starts again once this process ended (its note: {NOTE_FILE})"
            );
            true
        }
        Err(error) => {
            log::warn!("Updates: the relauncher didn't start ({error})");
            false
        }
    }
}

/// At the start: what the relauncher of the restart before did (on
/// Linux the restarter after a replaced package), into the log, and its
/// note removed.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn tell_at_start(app: &tauri::AppHandle) {
    use tauri::Manager as _;
    let Ok(dir) = app.state::<danywhere_core::app_paths::AppPaths>().log_dir() else {
        return;
    };
    for line in told(&dir.join(NOTE_FILE)) {
        log::info!("Updates: the restart: {line}");
    }
}

/// The note's lines, and the note removed.
pub(crate) fn told(note: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(note) else {
        return Vec::new();
    };
    let _ = std::fs::remove_file(note);
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests;
