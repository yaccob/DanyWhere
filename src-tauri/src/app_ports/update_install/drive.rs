//! DanyWhere: the door through which `scripts/update-try-run.ts` drives an
//! update's try-out without clicks, in a **debug build only** (the module
//! is compiled under `debug_assertions` alone, as `try_out` is): a release
//! never reads the variable and has no such door.
//!
//! `DANYWHERE_UPDATE_TRY_DRIVE` names a folder. At its start the app writes
//! one line to `state.jsonl` there (`started`: its version, its process id
//! and the update folder it keeps packages in), and one line at each change
//! of `UpdateLoad` (`load`). It reads commands from files `in/<name>.cmd`
//! in the order of their names, each removed before it runs, so that a
//! restart doesn't run it again, and answers each with a line (`done`):
//!
//!   load now        `load_update("after_dictation")`, as the view's button
//!   load at_quit    `load_update("at_quit")`, "Only at the next start"
//!   quit            the tray's Quit (`update_install::quit`)
//!   terminate       macOS: the app menu's Quit item on ⌘Q, its action
//!                   (`terminate:`) sent as a press of ⌘Q sends it
//!                   (`danywhere_platform::menu_quit`)
//!   work on|off     holds or ends a piece of work beside dictations
//!                   (`AppWork`), which keeps an install back as a
//!                   dictation does (`DictationGate`)
//!
//! A line is one JSON object with `kind`, `pid` and `at_ms` (wall clock).
//!
//! The start that has the variable keeps the door's folder, the update
//! file's address and the throwaway key in `update-try.json` in the data
//! folder (`KEPT_FILE`), and a start without the variables takes them from
//! there: the new version the system starts after an update gets none of
//! ours (macOS restarts through LaunchServices, whose process launchd owns;
//! Windows' installer starts it), and its `started` line says so
//! (`door`: `variables` or `kept_file`), so the script tells a version that
//! came back by itself from one it started. The script removes the file
//! after each cell.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use danywhere_core::updates::install::{AppWork, InstallWhen, UpdateLoad, WorkGuard};
use log::{info, warn};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

/// The folder of the door, from its variable.
pub(crate) const DRIVE_VAR: &str = "DANYWHERE_UPDATE_TRY_DRIVE";

/// The update file's address and the throwaway key (`try_out`).
pub(crate) const ENDPOINT_VAR: &str = "DANYWHERE_UPDATE_TRY_ENDPOINT";
pub(crate) const PUBKEY_VAR: &str = "DANYWHERE_UPDATE_TRY_PUBKEY";

/// The file in the data folder that keeps the values for a start without
/// the variables.
pub(crate) const KEPT_FILE: &str = "update-try.json";

/// The try-out's values: the door's folder, the update file, the key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TryValues {
    pub(crate) drive: Option<PathBuf>,
    pub(crate) endpoint: Option<String>,
    pub(crate) pubkey: Option<String>,
}

/// Where a start got its door from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DoorFrom {
    Variables,
    KeptFile,
}

impl DoorFrom {
    fn name(self) -> &'static str {
        match self {
            DoorFrom::Variables => "variables",
            DoorFrom::KeptFile => "kept_file",
        }
    }
}

/// The values a start goes by: its variables where they name a door,
/// else what an earlier start kept, else none.
pub(crate) fn choose(
    variables: TryValues,
    kept: Option<TryValues>,
) -> Option<(TryValues, DoorFrom)> {
    if variables.drive.is_some() {
        return Some((variables, DoorFrom::Variables));
    }
    kept.filter(|kept| kept.drive.is_some())
        .map(|kept| (kept, DoorFrom::KeptFile))
}

/// The kept values in `data_dir`, where they read.
pub(crate) fn read_kept(data_dir: &Path) -> Option<TryValues> {
    let text = std::fs::read_to_string(data_dir.join(KEPT_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keeps `values` in `data_dir` for a start without the variables.
pub(crate) fn write_kept(data_dir: &Path, values: &TryValues) -> std::io::Result<()> {
    let text = serde_json::to_string(values).map_err(std::io::Error::other)?;
    std::fs::write(data_dir.join(KEPT_FILE), text)
}

fn non_empty(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn from_variables() -> TryValues {
    TryValues {
        drive: non_empty(DRIVE_VAR).map(PathBuf::from),
        endpoint: non_empty(ENDPOINT_VAR),
        pubkey: non_empty(PUBKEY_VAR),
    }
}

/// What this process goes by, settled once: the try-out's plumbing of a
/// debug build, not the app's data.
static SETTLED: OnceLock<Option<(TryValues, DoorFrom)>> = OnceLock::new();

fn settled(app: &AppHandle) -> Option<&'static (TryValues, DoorFrom)> {
    SETTLED
        .get_or_init(|| {
            let data_dir = app
                .try_state::<danywhere_core::app_paths::AppPaths>()
                .and_then(|paths| paths.data_dir().ok());
            let kept = data_dir.as_deref().and_then(read_kept);
            let chosen = choose(from_variables(), kept);
            if let (Some((values, DoorFrom::Variables)), Some(dir)) = (&chosen, &data_dir) {
                if let Err(error) = write_kept(dir, values) {
                    warn!("Updates: the try-out's values couldn't be kept: {error}");
                }
            }
            chosen
        })
        .as_ref()
}

/// The update file and key the updater takes: the variables where both
/// are set, else those an earlier start kept with its door.
pub(crate) fn update_file(app: &AppHandle) -> (Option<String>, Option<String>) {
    let variables = from_variables();
    if variables.endpoint.is_some() && variables.pubkey.is_some() {
        return (variables.endpoint, variables.pubkey);
    }
    match settled(app) {
        Some((values, DoorFrom::KeptFile)) => (values.endpoint.clone(), values.pubkey.clone()),
        _ => (variables.endpoint, variables.pubkey),
    }
}

/// How often the folder is looked at for a command.
const EVERY: Duration = Duration::from_millis(200);

/// A command of the try-out's script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Load(InstallWhen),
    Quit,
    Terminate,
    Work(bool),
}

/// Reads one command; white space around it and between its words is
/// free, anything else is refused with why.
pub(crate) fn parse(text: &str) -> Result<Command, String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["load", "now"] => Ok(Command::Load(InstallWhen::AfterDictation)),
        ["load", "at_quit"] => Ok(Command::Load(InstallWhen::AtQuit)),
        ["quit"] => Ok(Command::Quit),
        ["terminate"] => Ok(Command::Terminate),
        ["work", "on"] => Ok(Command::Work(true)),
        ["work", "off"] => Ok(Command::Work(false)),
        _ => Err(format!("unknown command {text:?}")),
    }
}

/// One line of `state.jsonl`: `fields` with `kind`, `pid` and `at_ms`.
pub(crate) fn line(kind: &str, pid: u32, at_ms: u128, fields: Value) -> String {
    let mut object = match fields {
        Value::Object(object) => object,
        _ => serde_json::Map::new(),
    };
    object.insert("kind".into(), json!(kind));
    object.insert("pid".into(), json!(pid));
    object.insert("at_ms".into(), json!(at_ms));
    let mut text = Value::Object(object).to_string();
    text.push('\n');
    text
}

/// The command files waiting in `inbox`, in the order of their names;
/// anything not named `*.cmd` (a file still being written) waits.
pub(crate) fn waiting(inbox: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(inbox)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "cmd"))
        .collect();
    found.sort();
    found
}

fn folder() -> Option<PathBuf> {
    match SETTLED.get() {
        Some(settled) => settled
            .as_ref()
            .and_then(|(values, _)| values.drive.clone()),
        None => from_variables().drive,
    }
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or(0)
}

/// Appends a line to the folder's `state.jsonl`.
fn record_in(dir: &Path, kind: &str, fields: Value) {
    let text = line(kind, std::process::id(), now_ms(), fields);
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("state.jsonl"))
        .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(error) = written {
        warn!("Updates: the try-out's door couldn't write its state: {error}");
    }
}

/// A change of the installer's state, where the door is open.
pub(crate) fn told(load: &UpdateLoad) {
    if let Some(dir) = folder() {
        record_in(&dir, "load", json!({ "load": load }));
    }
}

/// Opens the door where its variable names a folder: the `started` line,
/// then a thread that runs the commands. After `update_install::manage`.
pub(crate) fn open(app: &AppHandle, update_dir: &Path) {
    let Some((values, from)) = settled(app) else {
        return;
    };
    let Some(dir) = values.drive.clone() else {
        return;
    };
    let inbox = dir.join("in");
    if let Err(error) = std::fs::create_dir_all(&inbox) {
        warn!("Updates: the try-out's door can't open {inbox:?}: {error}");
        return;
    }
    warn!(
        "Updates: the try-out's door is open (from the {}); a debug build only",
        from.name()
    );
    let now = super::installer(app).map_or(UpdateLoad::Idle, |installer| installer.now());
    let paths = app.try_state::<danywhere_core::app_paths::AppPaths>();
    let data_dir = paths.as_ref().and_then(|paths| paths.data_dir().ok());
    let log_dir = paths.as_ref().and_then(|paths| paths.log_dir().ok());
    record_in(
        &dir,
        "started",
        json!({
            "version": app.package_info().version.to_string(),
            "update_dir": update_dir,
            "data_dir": data_dir,
            "log_dir": log_dir,
            "load": now,
            "door": from.name(),
            "parent_pid": parent_pid(),
        }),
    );
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("update-try-door".into())
        .spawn(move || {
            let mut work: Option<WorkGuard> = None;
            loop {
                for file in waiting(&inbox) {
                    let text = std::fs::read_to_string(&file).unwrap_or_default();
                    if let Err(error) = std::fs::remove_file(&file) {
                        warn!("Updates: the try-out's door couldn't take {file:?}: {error}");
                        continue;
                    }
                    let answer = match parse(&text) {
                        Ok(command) => run(&app, command, &mut work),
                        Err(error) => Err(error),
                    };
                    info!(
                        "Updates: the try-out's door ran {:?}: {answer:?}",
                        text.trim()
                    );
                    let (ok, said) = match answer {
                        Ok(said) => (true, said),
                        Err(said) => (false, said),
                    };
                    record_in(
                        &dir,
                        "done",
                        json!({ "command": text.trim(), "ok": ok, "answer": said }),
                    );
                }
                std::thread::sleep(EVERY);
            }
        });
    if let Err(error) = spawned {
        warn!("Updates: no thread for the try-out's door: {error}");
    }
}

#[cfg(unix)]
fn parent_pid() -> Option<u32> {
    Some(std::os::unix::process::parent_id())
}

/// Windows: the script asks the system for the parent.
#[cfg(not(unix))]
fn parent_pid() -> Option<u32> {
    None
}

/// Runs one command; what it answered, or why it couldn't.
fn run(app: &AppHandle, command: Command, work: &mut Option<WorkGuard>) -> Result<String, String> {
    match command {
        Command::Load(when) => {
            // The same command the window calls.
            crate::commands::updates::load_update(app.clone(), when, None)
                .map(|started| format!("started: {started}"))
        }
        Command::Quit => {
            super::quit(app);
            Ok("quitting".into())
        }
        Command::Terminate => terminate(app),
        Command::Work(true) => {
            if work.is_some() {
                return Ok("already at work".into());
            }
            let guard = app
                .state::<AppWork>()
                .begin()
                .ok_or("new work is held off")?;
            *work = Some(guard);
            Ok("at work".into())
        }
        Command::Work(false) => Ok(if work.take().is_some() {
            "work ended".into()
        } else {
            "no work to end".into()
        }),
    }
}

/// The app menu's Quit, as a press of ⌘Q sends it: from AppKit's run loop,
/// never from inside the event loop's handler that runs this task, where
/// `terminate:` would wait for ever on the lock tao holds there.
#[cfg(target_os = "macos")]
fn terminate(app: &AppHandle) -> Result<String, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let sent = match objc2::MainThreadMarker::new() {
            Some(main) => danywhere_platform::menu_quit::quit_as_the_menu_does(main)
                .map_err(|error| error.to_string()),
            None => Err("not on the main thread".to_string()),
        };
        let _ = tx.send(sent);
    })
    .map_err(|error| error.to_string())?;
    rx.recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the main thread didn't run the Quit within 10 s".to_string())??;
    Ok("the app menu's Quit (⌘Q): sent".into())
}

#[cfg(not(target_os = "macos"))]
fn terminate(_app: &AppHandle) -> Result<String, String> {
    Err("terminate is macOS's ⌘Q; elsewhere only the tray's Quit installs".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_are_read_with_any_white_space() {
        assert_eq!(
            parse("load now\n"),
            Ok(Command::Load(InstallWhen::AfterDictation))
        );
        assert_eq!(
            parse("  load\tat_quit "),
            Ok(Command::Load(InstallWhen::AtQuit))
        );
        assert_eq!(parse("quit"), Ok(Command::Quit));
        assert_eq!(parse("terminate\r\n"), Ok(Command::Terminate));
        assert_eq!(parse("work on"), Ok(Command::Work(true)));
        assert_eq!(parse("work off"), Ok(Command::Work(false)));
    }

    #[test]
    fn anything_else_is_refused() {
        for text in ["", "load", "load later", "quit now", "LOAD NOW", "work"] {
            assert!(parse(text).is_err(), "{text:?} was taken");
        }
    }

    #[test]
    fn a_line_is_one_json_object_with_kind_pid_and_time() {
        let text = line("load", 42, 7, json!({ "load": UpdateLoad::Looking }));
        assert!(text.ends_with('\n') && text.matches('\n').count() == 1);
        let value: Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!(value["kind"], "load");
        assert_eq!(value["pid"], 42);
        assert_eq!(value["at_ms"], 7);
        assert_eq!(value["load"]["state"], "looking");
    }

    fn values(drive: &str) -> TryValues {
        TryValues {
            drive: Some(PathBuf::from(drive)),
            endpoint: Some("http://127.0.0.1:1/latest.json".into()),
            pubkey: Some("key".into()),
        }
    }

    #[test]
    fn the_variables_win_over_what_was_kept() {
        assert_eq!(
            choose(values("/now"), Some(values("/before"))),
            Some((values("/now"), DoorFrom::Variables))
        );
    }

    #[test]
    fn a_start_without_the_variables_takes_what_was_kept() {
        assert_eq!(
            choose(TryValues::default(), Some(values("/before"))),
            Some((values("/before"), DoorFrom::KeptFile))
        );
        // An address and key alone, as a person's try by hand, open no door.
        let without_door = TryValues {
            drive: None,
            ..values("/x")
        };
        assert_eq!(choose(without_door.clone(), None), None);
        assert_eq!(choose(TryValues::default(), Some(without_door)), None);
        assert_eq!(choose(TryValues::default(), None), None);
    }

    #[test]
    fn kept_values_read_back_and_a_broken_file_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_kept(dir.path()), None);
        write_kept(dir.path(), &values("/door")).unwrap();
        assert_eq!(read_kept(dir.path()), Some(values("/door")));
        std::fs::write(dir.path().join(KEPT_FILE), "{").unwrap();
        assert_eq!(read_kept(dir.path()), None);
    }

    #[test]
    fn commands_wait_in_the_order_of_their_names_and_only_when_whole() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["002.cmd", "001.cmd", "003.cmd.tmp", "010.cmd"] {
            std::fs::write(dir.path().join(name), "quit").unwrap();
        }
        let names: Vec<String> = waiting(dir.path())
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["001.cmd", "002.cmd", "010.cmd"]);
        assert!(waiting(&dir.path().join("none")).is_empty());
    }
}
