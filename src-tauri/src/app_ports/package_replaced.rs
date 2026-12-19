//! DanyWhere: the app's side of `danywhere_core::updates::replaced`: the
//! package on disk (`danywhere_platform::package_on_disk`: the bundle on
//! macOS, the deb's or rpm's program and its helpers' folders on Linux),
//! what runs beside a dictation, the notice while the new version waits,
//! the note against a second restart, and the restart itself, hidden, once
//! this process ended. A thread of its own looks now and then
//! (`replaced::LOOK_EVERY`, more often while a version waits). Whether the
//! settings window is in use is the core's `WindowUse`, which the
//! window's own word of a key or click and the person's opening of it feed
//! ([`window_heard`]).
//!
//! Windows looks at nothing: its installer ends the running DanyWhere
//! before it replaces it. Neither does an AppImage, a build without a
//! package, or a development build, unless `DANYWHERE_PACKAGE_WATCH_TRY`
//! is set in a debug build (the try with Homebrew on a Mac).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use danywhere_core::app_paths::AppPaths;
use danywhere_core::transcription_coordinator::StartsHolder;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::updates::install::{AppWork, DictationGate};
use danywhere_core::updates::replaced::{
    self, AppEnd, Busy, CopyKind, Ending, Replaced, ReplacedHost, RestartNote, WindowLook,
    WindowShut, WindowSignal, WindowUse,
};
use danywhere_platform::package_on_disk::DiskPackage;
use log::{info, warn};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::AppSide;

/// The note a restart for a replaced package leaves, in the data folder.
const NOTE_FILE: &str = "package_restart.json";

/// The word to a starter to start nothing (the person quit while the
/// restart was under way, or it was given up), in the data folder.
const STOP_FILE: &str = "package_restart_stop";

/// How long the window, taken off the screen for a restart and asked
/// whether it holds text typed and not saved, has to answer: its answer
/// comes after whatever it told before (`WindowUse::ask`), so a slow way
/// from the page to the app costs time, never a draft. No answer keeps the
/// restart off (`WindowUse::unsaved_by_answer`).
const WINDOW_ANSWERS_WITHIN: std::time::Duration = std::time::Duration::from_secs(3);

/// In a debug build: look all the same, for a try with real packages.
const TRY_SWITCH: &str = "DANYWHERE_PACKAGE_WATCH_TRY";

/// Kept in Tauri's state where this copy looks.
pub(crate) struct Watching(Arc<Replaced>);

/// Whether the settings window is in use, fed by its focus events and its
/// word of a key or a click; kept in Tauri's state from the start on,
/// wherever this copy looks or not.
pub(crate) struct MainWindowUse(WindowUse);

/// `signal` came from the main window: its focus, an input in it, or the
/// person opening it (`replaced::WindowSignal`).
pub(crate) fn window_heard(app: &AppHandle, signal: WindowSignal) {
    if let Some(window) = app.try_state::<MainWindowUse>() {
        window.0.heard(signal, Instant::now());
    }
}

/// The main window holds text typed and not saved, or no more.
pub(crate) fn unsaved_input(app: &AppHandle, unsaved: bool) {
    if let Some(window) = app.try_state::<MainWindowUse>() {
        window.0.unsaved(unsaved);
    }
}

/// The main window answered the question `asked` (`UnsavedInputAsked`):
/// it holds text typed and not saved, or not.
pub(crate) fn unsaved_input_answered(app: &AppHandle, asked: u32, unsaved: bool) {
    if let Some(window) = app.try_state::<MainWindowUse>() {
        window.0.answered(asked, unsaved);
    }
}

/// The main window's page began to load anew (a reload, a web process
/// that ended and was loaded again), or the window is gone: what was
/// typed there went with it.
pub(crate) fn main_page_gone(app: &AppHandle) {
    if let Some(window) = app.try_state::<MainWindowUse>() {
        window.0.page_gone();
    }
}

/// The app ends, as `ending` says: a package replaced on disk restarts
/// nothing from now on. Where a restart had begun and this end isn't its
/// own, its starter is told to start nothing. Whether the app is to end:
/// not where it is the end a restart given up asked for (the caller keeps
/// it from happening, `ExitRequestApi::prevent_exit`).
pub(crate) fn app_ends<R: tauri::Runtime>(app: &AppHandle<R>, ending: Ending) -> bool {
    let Some(watching) = app.try_state::<Watching>() else {
        return true;
    };
    match watching.0.app_ends(ending) {
        AppEnd::NoRestart => true,
        AppEnd::Restarts => {
            info!("Package: the app ends for its restart");
            true
        }
        AppEnd::StopStarter => {
            info!("Package: the app is quit while its restart is under way; nothing starts again");
            write_stop(app);
            true
        }
        AppEnd::KeepRunning => {
            info!("Package: the end a restart given up asked for doesn't happen; the app runs on");
            false
        }
    }
}

/// `RunEvent::ExitRequested` with `code`: whether the app is to end; not
/// where it is the end a restart given up asked for (the caller keeps it
/// from happening, `ExitRequestApi::prevent_exit`).
pub(crate) fn exit_requested<R: tauri::Runtime>(app: &AppHandle<R>, code: Option<i32>) -> bool {
    app_ends(app, ending_of(code))
}

/// How the app's end with `code` came (`RunEvent::ExitRequested`): the
/// restart's own end has its exit code (`replaced::RESTART_EXIT_CODE`).
pub(crate) fn ending_of(code: Option<i32>) -> Ending {
    if code == Some(replaced::RESTART_EXIT_CODE) {
        Ending::OwnRestart
    } else {
        Ending::Other
    }
}

fn stop_path<R: tauri::Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.state::<AppPaths>()
        .data_dir()
        .ok()
        .map(|dir| dir.join(STOP_FILE))
}

fn forget_stop_at(path: Option<PathBuf>) {
    if let Some(path) = path {
        match std::fs::remove_file(&path) {
            Ok(()) => info!("Package: a word to stop left by an earlier restart is gone"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => warn!("Package: a word to stop left behind stays ({error})"),
        }
    }
}

fn write_stop<R: tauri::Runtime>(app: &AppHandle<R>) {
    let Some(path) = stop_path(app) else {
        warn!("Package: no data folder for the starter's word to stop");
        return;
    };
    if let Err(error) = std::fs::write(&path, b"") {
        warn!("Package: the starter's word to stop isn't written: {error}");
    }
}

/// Kept in Tauri's state before any window opens.
pub(crate) fn keep_window_use(app: &AppHandle) {
    app.manage(MainWindowUse(WindowUse::default()));
}

/// What kind of copy runs, and its package on disk where it has one.
fn this_copy(paths: &AppPaths) -> (CopyKind, Option<DiskPackage>) {
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(_) => return (CopyKind::Other, None),
    };
    // The helpers' folders, whose files count for the package's state on
    // Linux; the bundle holds them on macOS.
    let folders = ["danywhere-live-host", "danywhere-llm-host"]
        .into_iter()
        .filter_map(|folder| paths.resource(folder).ok())
        .collect();
    copy_of(program, folders)
}

#[cfg(target_os = "macos")]
fn copy_of(program: PathBuf, _folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    let bundle = program
        .parent()
        .filter(|folder| folder.ends_with("Contents/MacOS"))
        .and_then(|folder| folder.parent())
        .and_then(|contents| contents.parent())
        .map(PathBuf::from);
    match bundle {
        Some(bundle) => (CopyKind::MacBundle, Some(DiskPackage::bundle(bundle))),
        None => (CopyKind::Other, None),
    }
}

#[cfg(target_os = "linux")]
fn copy_of(program: PathBuf, folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    use tauri::utils::config::BundleType;
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::Deb | BundleType::Rpm) => (
            CopyKind::LinuxPackage,
            Some(DiskPackage::program(program, folders)),
        ),
        Some(BundleType::AppImage) => (CopyKind::AppImage, None),
        _ => (CopyKind::Other, None),
    }
}

#[cfg(target_os = "windows")]
fn copy_of(_program: PathBuf, _folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    (CopyKind::Windows, None)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn copy_of(_program: PathBuf, _folders: Vec<PathBuf>) -> (CopyKind, Option<DiskPackage>) {
    (CopyKind::Other, None)
}

fn note_path(app: &AppHandle) -> Option<PathBuf> {
    app.state::<AppPaths>()
        .data_dir()
        .ok()
        .map(|dir| dir.join(NOTE_FILE))
}

fn read_note(app: &AppHandle) -> Option<RestartNote> {
    let text = std::fs::read(note_path(app)?).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Whether a notice waits for the overlay at `now` (`state`'s, against
/// the notices of `store` read now): only one that is still there, or may
/// not be raised yet; one the person dismissed in the window waits no
/// more (`DictationState::notice_owed`).
fn notice_owed(
    state: &danywhere_core::dictation_state::DictationState,
    store: &danywhere_core::notices::NoticeStore,
    now: Instant,
) -> bool {
    let active = danywhere_core::notices::active(store);
    state.notice_owed(
        |source, code| {
            active
                .iter()
                .any(|notice| notice.source == source && notice.code == code)
        },
        now,
    )
}

/// Asks the window (`ask`: sends the question with its number) whether it
/// holds text typed and not saved, and waits `within` for its answer;
/// whether that, or no answer, keeps the restart off
/// (`WindowUse::unsaved_by_answer`).
fn ask_window(
    window_use: &WindowUse,
    ask: impl FnOnce(u32) -> Result<(), String>,
    within: std::time::Duration,
) -> bool {
    let asked = window_use.ask();
    let answer = match ask(asked) {
        Ok(()) => window_use.answer_within(asked, within),
        Err(error) => {
            warn!("Package: the window isn't asked for text typed ({error})");
            None
        }
    };
    if answer.is_none() {
        warn!(
            "Package: the window didn't say within {}s whether it holds text typed",
            within.as_secs()
        );
    }
    window_use.unsaved_by_answer(answer)
}

/// The app as the restart asks it.
struct Host(AppHandle);

impl ReplacedHost for Host {
    fn busy(&self) -> Busy {
        let app = &self.0;
        let context_keys = app
            .try_state::<danywhere_core::context_keys::ContextKeys>()
            .is_some_and(|keys| keys.at_work());
        let typed_keys = crate::shortcut::typed_keys::of(app).is_some_and(|keys| keys.holding());
        let clipboard =
            danywhere_platform::clipboard_restore::restore_pending(&*super::platform::host(app));
        // Asked on this thread, which holds no lock the main thread takes:
        // the window's getters wait for the main thread.
        let window = app.get_webview_window("main").is_some_and(|window| {
            let look = WindowLook {
                shown: window.is_visible().unwrap_or(false),
                // A state the system doesn't tell counts as not minimized.
                minimized: window.is_minimized().unwrap_or(false),
            };
            app.try_state::<MainWindowUse>()
                .is_some_and(|window| window.0.in_use(look, Instant::now()))
        });
        let download = app
            .try_state::<Arc<danywhere_transcription::model::ModelManager>>()
            .is_some_and(|models| {
                !models
                    .download_tokens()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .is_empty()
            });
        let update = super::update_install::installer(app)
            .is_some_and(|installer| installer.now().under_way());
        let copy = app
            .try_state::<danywhere_platform::clipboard_copy::Copies>()
            .is_some_and(|copies| copies.at_work());
        let notice = match (
            app.try_state::<danywhere_core::dictation_state::DictationState>(),
            app.try_state::<danywhere_core::notices::NoticeStore>(),
        ) {
            (Some(state), Some(store)) => notice_owed(&state, &store, Instant::now()),
            _ => false,
        };
        Busy {
            dictation: false,
            context_keys,
            typed_keys,
            clipboard,
            window,
            download,
            copy,
            notice,
            update,
        }
    }

    fn waiting(&self, version: Option<&str>) {
        replaced::tell_waiting(&AppSide::of(&self.0), version);
    }

    fn keep_note(&self, note: Option<&RestartNote>) {
        let Some(path) = note_path(&self.0) else {
            return;
        };
        let kept = match note {
            Some(note) => serde_json::to_vec(note)
                .map_err(std::io::Error::other)
                .and_then(|bytes| std::fs::write(&path, bytes)),
            None => match std::fs::remove_file(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            },
        };
        if let Err(error) = kept {
            warn!("Package: the restart's note isn't kept: {error}");
        }
    }

    // Asked on the looking thread: the window's getters wait for the main
    // thread, which holds no lock this thread does.
    fn shut_window(&self) -> WindowShut {
        let Some(window) = self.0.get_webview_window("main") else {
            return WindowShut::default();
        };
        let was_shown =
            window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
        let had_focus = was_shown && window.is_focused().unwrap_or(false);
        if was_shown {
            if let Err(error) = window.hide() {
                warn!("Package: the window isn't hidden for the restart ({error})");
            }
        }
        // Asked also of a hidden window: what it told last may still be on
        // its way. Its answer comes after it.
        let Some(window_use) = self.0.try_state::<MainWindowUse>() else {
            return WindowShut {
                was_shown,
                had_focus,
                unsaved_or_unknown: false,
            };
        };
        let unsaved_or_unknown = ask_window(
            &window_use.0,
            |asked| {
                (crate::app_events::UnsavedInputAsked { asked })
                    .emit(&self.0)
                    .map_err(|error| error.to_string())
            },
            WINDOW_ANSWERS_WITHIN,
        );
        WindowShut {
            was_shown,
            had_focus,
            unsaved_or_unknown,
        }
    }

    fn window_used_since(&self, since: Instant) -> bool {
        self.0
            .try_state::<MainWindowUse>()
            .is_some_and(|window| window.0.used_since(since))
    }

    fn reopen_window(&self, focus: bool) {
        info!("Package: the restart doesn't come; the window comes back");
        if focus {
            super::main_window::show_main_window_by_app(&self.0);
        } else if let Some(window) = self.0.get_webview_window("main") {
            // Behind whatever has the focus now, as it was.
            if let Err(error) = window.show() {
                warn!("Package: the window doesn't come back ({error})");
            }
        }
    }

    fn forget_stop(&self) {
        forget_stop_at(stop_path(&self.0));
    }

    fn start_restarter(&self) -> bool {
        start_after_this_process(&self.0, stop_path(&self.0))
    }

    fn stop_starter(&self) {
        write_stop(&self.0);
    }

    /// Ends DanyWhere through `RunEvent::Exit` (the settings' last change,
    /// the clipboard, the sound given back), with the restart's own exit
    /// code; the starter starts the package on disk once this process
    /// ended, hidden: nobody asked for the window.
    fn exit(&self) {
        self.0.exit(replaced::RESTART_EXIT_CODE);
    }
}

#[cfg(target_os = "macos")]
fn start_after_this_process(app: &AppHandle, stop: Option<PathBuf>) -> bool {
    super::update_install::relaunch::after_this_process_with(app, &["--start-hidden"], stop)
}

/// The restarter on Linux, for `/bin/sh -c`: its arguments are the old
/// process's id, the tenths of a second it waits for it to end, the tenths
/// it waits after asking it to end (TERM) before it ends it (KILL), its
/// note, the word to stop (a file whose presence starts nothing and ends
/// nothing, whenever it comes while it waits: the person quit during the
/// restart, or it was given up, which happens before its wait is over,
/// `replaced::RESTART_GIVEN_UP_AFTER`; the old process may then take as
/// long as its Quit needs, an install that asks for a password, and is
/// never asked to end; once it asked the old process to end, a word is
/// that end's own and starts the new one all the same), then the program
/// and its arguments. It starts the program only
/// once the old process is gone: before, the single-instance check of the
/// new one would find the old one and hand its start over, and no
/// DanyWhere would run. A process that ended and wasn't reaped yet (a
/// zombie, which `kill -0` still finds) counts as gone. What it did goes
/// into the note in the log folder, as the relauncher's on macOS does,
/// which the next start writes into the log (`relaunch::tell_at_start`):
/// a restart that started nothing says why there. A note that can't be
/// written starts the program all the same.
#[cfg(any(target_os = "linux", all(test, unix)))]
const LINUX_RESTARTER: &str = r#"pid=$1; ends=$2; killed=$3; note=$4; stop=$5; shift 5
say() { printf '%s\n' "$*" >>"$note"; }
gone() {
  kill -0 "$pid" 2>/dev/null || return 0
  state=$(sed -n 's/^.*) \(.\).*$/\1/p' "/proc/$pid/stat" 2>/dev/null)
  [ "$state" = Z ] || [ "$state" = X ]
}
told() { [ -n "$stop" ] && [ -e "$stop" ]; }
stopped() {
  told || return 1
  rm -f "$stop"
  say "the app was quit, or its restart given up; nothing started, nothing ended"
}
wait_for() { n=0; while ! gone && ! told && [ "$n" -lt "$1" ]; do sleep 0.1; n=$((n + 1)); done; }
# A note that can't be kept is no reason to start nothing: `true`, never
# the special builtin `:`, whose failed redirection would end the shell.
true 2>/dev/null >"$note" || note=/dev/null
wait_for "$ends"
stopped && exit 0
if ! gone; then
  say "the old process $pid still runs after $ends tenths of a second; asked to end (TERM)"
  kill -TERM "$pid" 2>/dev/null
  # The old process hears TERM as any end and leaves a word to stop on its
  # way out: from here on a word is this restarter's own doing.
  word=$stop; stop=
  wait_for "$killed"
  [ -n "$word" ] && rm -f "$word"
fi
stopped && exit 0
if ! gone; then
  say "the old process $pid still runs after TERM; ended (KILL)"
  kill -KILL "$pid" 2>/dev/null
  wait_for 50
fi
stopped && exit 0
if gone; then
  say "the old process $pid ended; starting $1"
  exec "$@" </dev/null >/dev/null 2>>"$note"
fi
say "the old process $pid still runs; nothing started"
exit 1"#;

/// How long the restarter waits for this process to end by itself, and
/// after asking it to, in tenths of a second.
#[cfg(any(target_os = "linux", all(test, unix)))]
const LINUX_ENDS_WITHIN_TENTHS: u32 = 600;
#[cfg(target_os = "linux")]
const LINUX_KILLED_AFTER_TENTHS: u32 = 100;

/// A program of the system's shell, in a process group of its own, waits
/// until this process ended ([`LINUX_RESTARTER`]) and starts the program
/// again.
#[cfg(target_os = "linux")]
fn start_after_this_process(app: &AppHandle, stop: Option<PathBuf>) -> bool {
    use std::os::unix::process::CommandExt as _;
    let env = app.env();
    let Ok(program) = tauri::process::current_binary(&env) else {
        return false;
    };
    let mut args: Vec<std::ffi::OsString> = env.args_os.iter().skip(1).cloned().collect();
    if !args.iter().any(|arg| arg == "--start-hidden") {
        args.push("--start-hidden".into());
    }
    let note = match app.state::<AppPaths>().log_dir() {
        Ok(dir) => dir.join(super::update_install::relaunch::NOTE_FILE),
        Err(_) => std::env::temp_dir().join(super::update_install::relaunch::NOTE_FILE),
    };
    let spawned = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(LINUX_RESTARTER)
        .arg("danywhere-restart")
        .arg(std::process::id().to_string())
        .arg(LINUX_ENDS_WITHIN_TENTHS.to_string())
        .arg(LINUX_KILLED_AFTER_TENTHS.to_string())
        .arg(note)
        .arg(stop.unwrap_or_default())
        .arg(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn();
    match spawned {
        Ok(_) => {
            info!(
                "Package: DanyWhere starts again once this process ended (its note: {})",
                super::update_install::relaunch::NOTE_FILE
            );
            true
        }
        Err(error) => {
            warn!("Package: the restarter didn't start ({error})");
            false
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn start_after_this_process(_app: &AppHandle, _stop: Option<PathBuf>) -> bool {
    false
}

/// Looks at the package where this copy is one that may be replaced;
/// after the installer, the coordinator and the collected context are in
/// Tauri's state.
pub(crate) fn start(app: &AppHandle) {
    // A word to stop that an earlier run left (its starter ended before it
    // read it) is for nobody now: this process's starter, if any, is done.
    forget_stop_at(stop_path(app));
    let (kind, disk) = this_copy(&app.state::<AppPaths>());
    let tried_out =
        cfg!(debug_assertions) && danywhere_core::env_vars::env_flag_enabled(TRY_SWITCH);
    let Some(disk) = disk.filter(|_| replaced::watched(kind, cfg!(debug_assertions), tried_out))
    else {
        info!("Package: {kind:?} isn't looked at for a replacement");
        return;
    };
    let board = app.state::<TranscriptionCoordinator>().phase_board();
    let work = app.state::<AppWork>().inner().clone();
    let jobs: Option<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>> =
        app.try_state::<Arc<danywhere_transcription::transcription_jobs::TranscriptionJobManager>>(
        )
        .map(|jobs| jobs.inner().clone());
    // Its own holds: letting go of them never lets go of the update's.
    let gate = DictationGate::new(board, work, move || {
        jobs.as_ref().is_some_and(|jobs| jobs.at_work())
    })
    .held_as(StartsHolder::Replaced);
    let running = app.package_info().version.to_string();
    let replaced = Arc::new(Replaced::new(
        running,
        read_note(app),
        disk,
        gate,
        Host(app.clone()),
    ));
    app.manage(Watching(replaced.clone()));
    let spawned = std::thread::Builder::new()
        .name("package-replaced".into())
        // Never ends: a restart that doesn't end the app is given up and
        // tried again (`replaced::RESTART_GIVEN_UP_AFTER`).
        .spawn(move || loop {
            let step = replaced.look(Instant::now());
            std::thread::sleep(step.next_look());
        });
    match spawned {
        Ok(_) => info!("Package: {kind:?} is looked at for a replacement"),
        Err(error) => warn!("Package: no thread to look at the package: {error}"),
    }
}

/// The version of the whole package on disk now, read now; `None` where
/// this copy doesn't look or it isn't whole.
pub(crate) fn version_on_disk(app: &AppHandle) -> Option<String> {
    app.try_state::<Watching>()?.0.version_on_disk()
}

/// The version installed now, for the update offer, without a look at the
/// disk (`replaced::installed_now`).
pub(crate) fn installed_now(app: &AppHandle) -> String {
    let running = app.package_info().version.to_string();
    let seen = app
        .try_state::<Watching>()
        .and_then(|watching| watching.0.last_seen_on_disk());
    replaced::installed_now(&running, seen.as_deref())
}

#[cfg(all(test, unix))]
mod tests {
    use super::LINUX_RESTARTER;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// A process that isn't the test's child (so it doesn't linger as a
    /// zombie once ended) and ignores TERM where `stubborn`; its id.
    fn old_process(stubborn: bool) -> u32 {
        let trap = if stubborn { "trap '' TERM; " } else { "" };
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("({trap}exec sleep 30) >/dev/null 2>&1 & echo $!"))
            .output()
            .unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    fn restarters_note(note: &Path) -> std::path::PathBuf {
        note.with_file_name("restart-after-update.txt")
    }

    fn alive(pid: u32) -> bool {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    }

    /// Runs the restarter for `pid`, its note beside `note`; the program it
    /// starts notes whether the old process was still there.
    fn restart(pid: u32, ends: u32, killed: u32, note: &Path) -> std::process::ExitStatus {
        restart_unless(pid, ends, killed, note, Path::new(""))
    }

    /// [`restart`] with a word to stop at `stop`.
    fn restart_unless(
        pid: u32,
        ends: u32,
        killed: u32,
        note: &Path,
        stop: &Path,
    ) -> std::process::ExitStatus {
        Command::new("/bin/sh")
            .arg("-c")
            .arg(LINUX_RESTARTER)
            .arg("danywhere-restart")
            .arg(pid.to_string())
            .arg(ends.to_string())
            .arg(killed.to_string())
            .arg(restarters_note(note))
            .arg(stop)
            .arg("/bin/sh")
            .arg("-c")
            .arg(format!(
                // A zombie, ended and not reaped, counts as gone.
                "s=$(sed -n 's/^.*) \\(.\\).*$/\\1/p' /proc/{pid}/stat 2>/dev/null); \
                 if kill -0 {pid} 2>/dev/null && [ \"$s\" != Z ]; then echo old-still-there; \
                 else echo started; fi > '{}'",
                note.display()
            ))
            .status()
            .unwrap()
    }

    #[test]
    fn the_new_process_starts_once_the_old_one_ended_by_itself() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let pid = old_process(false);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        assert!(restart(pid, 50, 10, &note).success());
        killer.join().unwrap();
        assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), "started");
    }

    /// An old process that doesn't end within the wait: asked, then ended,
    /// and only then the new one starts, never beside it.
    #[test]
    fn an_old_process_that_hangs_is_ended_before_the_new_one_starts() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let pid = old_process(true);
        let started = Instant::now();
        assert!(restart(pid, 2, 2, &note).success());
        assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), "started");
        assert!(!alive(pid));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// The old process ended, but its parent hasn't reaped it yet: it is a
    /// zombie, which `kill -0` still finds. It is gone all the same, and
    /// the new one starts at once, rather than after TERM and KILL, which
    /// a zombie ignores, with nothing started in the end.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_old_process_ended_and_not_reaped_yet_is_gone() {
        use std::io::BufRead as _;
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        // `sleep 0.1` ends at once; its parent, `exec`ed into a long sleep,
        // never reaps it.
        let mut parent = Command::new("/bin/sh")
            .arg("-c")
            .arg("sleep 0.1 & echo $!; exec sleep 30")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufReader::new(parent.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let zombie: u32 = line.trim().parse().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(alive(zombie), "kill -0 still finds the zombie");
        let started = Instant::now();
        let status = restart(zombie, 20, 10, &note);
        let _ = parent.kill();
        let _ = parent.wait();
        assert!(status.success(), "{status:?}");
        assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), "started");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    /// What the restarter did is in its note for the next start's log, and
    /// so is a restart that started nothing.
    #[test]
    fn the_restarter_says_what_it_did_in_its_note() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let pid = old_process(true);
        assert!(restart(pid, 1, 1, &note).success());
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(said.contains("asked to end (TERM)"), "{said}");
        assert!(
            said.contains(&format!("the old process {pid} ended")),
            "{said}"
        );
        // A process the restarter can't end: our own test process.
        let ours = std::process::id();
        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg(
                LINUX_RESTARTER
                    .replace("kill -TERM", ": ")
                    .replace("kill -KILL", ": "),
            )
            .arg("danywhere-restart")
            .arg(ours.to_string())
            .args(["1", "1"])
            .arg(restarters_note(&note))
            .arg("")
            .arg("/bin/true")
            .status()
            .unwrap();
        assert!(!status.success());
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(said.contains("nothing started"), "{said}");
    }

    /// The log folder is gone or can't be written (the app's own log
    /// drops its lines then and the app runs on): the restarter can't
    /// keep its note, and starts the new version all the same. The app
    /// counts it as started (`start_restarter` is true once the shell is
    /// spawned) and ends itself; nothing else would bring DanyWhere back.
    #[test]
    fn a_note_that_cant_be_kept_still_starts_the_new_process() {
        let folder = tempfile::tempdir().unwrap();
        let started = folder.path().join("started");
        let pid = old_process(false);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        let status = Command::new("/bin/sh")
            .arg("-c")
            .arg(LINUX_RESTARTER)
            .arg("danywhere-restart")
            .arg(pid.to_string())
            .args(["50", "10"])
            .arg(folder.path().join("no-such-folder").join("note"))
            .arg("")
            .arg("/bin/sh")
            .arg("-c")
            .arg(format!("echo started > '{}'", started.display()))
            .stderr(Stdio::null())
            .status()
            .unwrap();
        killer.join().unwrap();
        assert!(started.exists(), "the new process started ({status:?})");
    }

    /// The old process, asked to end (TERM) by the restarter after its
    /// wait, hears it as any signal and leaves a word to stop on its way
    /// out (`app_ends` with `Ending::Other`): that word is the restarter's
    /// own doing, and the new process starts all the same, or no
    /// DanyWhere would run at all.
    #[test]
    fn the_word_its_own_term_brings_about_starts_the_new_process_all_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        let out = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!(
                "(trap \": > '{}'; exit 0\" TERM; while :; do sleep 0.05; done) \
                 >/dev/null 2>&1 & echo $!",
                stop.display()
            ))
            .output()
            .unwrap();
        let pid: u32 = String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let status = restart_unless(pid, 3, 30, &note, &stop);
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        assert!(status.success(), "{status:?}");
        assert_eq!(
            std::fs::read_to_string(&note).unwrap_or_default().trim(),
            "started",
            "{}",
            std::fs::read_to_string(restarters_note(&note)).unwrap_or_default()
        );
    }

    /// The person quit while the restart was under way, or it was given
    /// up: its word to stop lies there once the old process is gone, and
    /// nothing starts; the word goes, and the note says why.
    #[test]
    fn a_word_to_stop_starts_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        std::fs::write(&stop, "").unwrap();
        let pid = old_process(false);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let _ = Command::new("kill").arg(pid.to_string()).status();
        });
        assert!(restart_unless(pid, 50, 10, &note, &stop).success());
        killer.join().unwrap();
        assert!(!note.exists(), "nothing started");
        assert!(!stop.exists(), "the word goes");
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(said.contains("nothing started"), "{said}");
    }

    /// The person quits while the restarter waits, with an install at the
    /// Quit that takes longer than the restarter's wait: its word to stop
    /// ends the wait at once, and the old process is never asked to end
    /// nor ended, and nothing starts.
    #[test]
    fn a_word_to_stop_while_it_waits_ends_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note");
        let stop = folder.path().join("stop");
        let pid = old_process(false);
        let word = stop.clone();
        let quit = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            std::fs::write(word, "").unwrap();
        });
        let started = Instant::now();
        assert!(restart_unless(pid, 10, 10, &note, &stop).success());
        quit.join().unwrap();
        assert!(alive(pid), "neither asked to end nor ended");
        assert!(!note.exists(), "nothing started");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        let said = std::fs::read_to_string(restarters_note(&note)).unwrap();
        assert!(!said.contains("TERM"), "{said}");
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}

/// The app's side of an end of the app, on Tauri's mock runtime: what a
/// Quit leaves on disk for the starter, and what the restart's own end
/// does once the restart was given up.
#[cfg(test)]
mod app_end_tests {
    use super::*;
    use danywhere_core::app_paths::SystemDirs;
    use danywhere_core::updates::install::StartsGate;
    use danywhere_core::updates::replaced::{OnDisk, PackageOnDisk, Step, SETTLED_AFTER};

    struct Disk;
    impl PackageOnDisk for Disk {
        fn look(&self) -> OnDisk {
            OnDisk::whole("99.0.0")
        }
    }

    struct Gate;
    impl StartsGate for Gate {
        fn idle(&self) -> bool {
            true
        }
        fn hold_if_idle(&self) -> bool {
            true
        }
        fn hold(&self) {}
        fn release(&self) {}
    }

    struct Quiet;
    impl ReplacedHost for Quiet {
        fn busy(&self) -> Busy {
            Busy::default()
        }
        fn waiting(&self, _version: Option<&str>) {}
        fn keep_note(&self, _note: Option<&RestartNote>) {}
        fn shut_window(&self) -> WindowShut {
            WindowShut::default()
        }
        fn window_used_since(&self, _since: Instant) -> bool {
            false
        }
        fn reopen_window(&self, _focus: bool) {}
        fn forget_stop(&self) {}
        fn start_restarter(&self) -> bool {
            true
        }
        fn stop_starter(&self) {}
        fn exit(&self) {}
    }

    /// A mock app whose data folder is `folder`, with a restart for a
    /// replaced package under way since `t0`.
    fn app_restarting(folder: &std::path::Path) -> (tauri::App<tauri::test::MockRuntime>, Instant) {
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        app.manage(AppPaths::new(
            SystemDirs::default(),
            Some(folder.to_path_buf()),
            None,
        ));
        let replaced = Replaced::new("0.11.0", None, Disk, Gate, Quiet);
        let t0 = Instant::now();
        replaced.look(t0);
        assert_eq!(
            replaced.look(t0 + SETTLED_AFTER),
            Step::Restarts("99.0.0".into())
        );
        app.manage(Watching(Arc::new(replaced)));
        (app, t0)
    }

    /// The tray's Quit, or ⌘Q or a signal before the restart's own end,
    /// after the restart began: the word to stop lies in the data folder
    /// for the starter, and the app ends.
    #[test]
    fn a_quit_after_the_restart_began_leaves_the_word_to_stop() {
        for ending in [Ending::Person, Ending::Other] {
            let folder = tempfile::tempdir().unwrap();
            let (app, _) = app_restarting(folder.path());
            assert!(app_ends(app.handle(), ending), "{ending:?}");
            assert!(folder.path().join(STOP_FILE).exists(), "{ending:?}");
        }
    }

    /// The restart's own end, told by its exit code, leaves no word, and
    /// the `RunEvent::Exit` after it none either.
    #[test]
    fn the_restarts_own_end_leaves_no_word_to_stop() {
        assert_eq!(
            ending_of(Some(replaced::RESTART_EXIT_CODE)),
            Ending::OwnRestart
        );
        assert_eq!(ending_of(Some(0)), Ending::Other);
        assert_eq!(ending_of(None), Ending::Other);
        let folder = tempfile::tempdir().unwrap();
        let (app, _) = app_restarting(folder.path());
        assert!(app_ends(app.handle(), Ending::OwnRestart));
        assert!(app_ends(app.handle(), Ending::Other));
        assert!(!folder.path().join(STOP_FILE).exists());
    }

    /// The end the restart asks for, told by its exit code, as
    /// `RunEvent::ExitRequested` hears it: the app ends; once the restart
    /// was given up it doesn't, and a Quit's end (code 0) still does.
    #[test]
    fn the_exit_requested_follows_whose_end_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let (app, t0) = app_restarting(folder.path());
        app.state::<Watching>()
            .0
            .look(t0 + SETTLED_AFTER + replaced::RESTART_GIVEN_UP_AFTER);
        assert!(!exit_requested(
            app.handle(),
            Some(replaced::RESTART_EXIT_CODE)
        ));
        assert!(exit_requested(app.handle(), Some(0)));
        let folder = tempfile::tempdir().unwrap();
        let (app, _) = app_restarting(folder.path());
        assert!(exit_requested(
            app.handle(),
            Some(replaced::RESTART_EXIT_CODE)
        ));
        assert!(!folder.path().join(STOP_FILE).exists());
        assert!(exit_requested(app.handle(), None));
        assert!(
            !folder.path().join(STOP_FILE).exists(),
            "Exit after its own end"
        );
    }

    /// The question to the window: an answer that comes counts, one that
    /// doesn't come keeps the restart off a few times, then the window's
    /// last word counts; a question that can't be sent is no answer.
    #[test]
    fn the_window_is_asked_and_its_answer_waited_for() {
        let window = Arc::new(WindowUse::default());
        let answering = window.clone();
        let within = std::time::Duration::from_millis(300);
        assert!(ask_window(
            &window,
            move |asked| {
                std::thread::spawn(move || answering.answered(asked, true));
                Ok(())
            },
            std::time::Duration::from_secs(5)
        ));
        let answering = window.clone();
        assert!(!ask_window(
            &window,
            move |asked| {
                std::thread::spawn(move || answering.answered(asked, false));
                Ok(())
            },
            std::time::Duration::from_secs(5)
        ));
        for _ in 1..replaced::UNANSWERED_AT_MOST {
            assert!(ask_window(&window, |_| Ok(()), within), "not known");
        }
        assert!(
            !ask_window(&window, |_| Err("no window".into()), within),
            "the last word: nothing typed"
        );
    }

    /// A notice owed to the overlay holds the restart while it is raised,
    /// and in the moment before (owed, not raised yet); dismissed, it holds
    /// it no more once it was missing for a moment.
    #[test]
    fn a_notice_owed_holds_the_restart_while_it_may_still_show() {
        use danywhere_core::dictation_state::{DictationState, NOTICE_RAISED_WITHIN};
        use danywhere_core::notices::{self, Notice, NoticeCode, NoticeSource};
        let app = danywhere_core::fake_app::FakeApp::default();
        let state = DictationState::default();
        let t0 = Instant::now();
        assert!(!notice_owed(&state, &app.notices, t0));
        state.own_keys().not_sent(true);
        assert!(notice_owed(&state, &app.notices, t0), "not raised yet");
        notices::raise_without_overlay(
            &app,
            Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys),
        );
        let later = t0 + NOTICE_RAISED_WITHIN * 3;
        assert!(notice_owed(&state, &app.notices, later), "raised");
        notices::clear(&app, NoticeSource::Keys);
        assert!(notice_owed(&state, &app.notices, later), "a moment");
        assert!(
            !notice_owed(&state, &app.notices, later + NOTICE_RAISED_WITHIN),
            "dismissed"
        );
    }

    /// A restart is given up, and its word to stop written, before either
    /// starter gives up waiting for the old process: Linux's asks it to
    /// end (TERM) after its wait, macOS's starts the new version beside
    /// it, which hands its start over to the old one and ends. Given up
    /// later, neither would ever be reached. Windows has no starter.
    #[cfg(unix)]
    #[test]
    fn a_restart_is_given_up_before_a_starter_stops_waiting() {
        let linux = std::time::Duration::from_millis(u64::from(LINUX_ENDS_WITHIN_TENTHS) * 100);
        let mac = crate::app_ports::update_install::relaunch::OLD_ENDS_WITHIN;
        assert!(replaced::RESTART_GIVEN_UP_AFTER < linux, "Linux");
        assert!(replaced::RESTART_GIVEN_UP_AFTER < mac, "macOS");
    }

    /// A restart given up (no end heard within its limit): the end it
    /// asked for, heard afterwards, is kept from happening.
    #[test]
    fn the_end_a_given_up_restart_asked_for_is_kept_from_happening() {
        let folder = tempfile::tempdir().unwrap();
        let (app, t0) = app_restarting(folder.path());
        let watching = app.state::<Watching>();
        watching
            .0
            .look(t0 + SETTLED_AFTER + replaced::RESTART_GIVEN_UP_AFTER);
        assert!(!app_ends(app.handle(), Ending::OwnRestart), "runs on");
        assert!(
            app_ends(app.handle(), Ending::Person),
            "a Quit still ends it"
        );
    }
}
