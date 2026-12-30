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
//!   load at_quit    `load_update("at_quit")`, "Install at the next start"
//!   quit            the tray's Quit (`danywhere_core::quit::asked`)
//!   terminate       macOS: the app menu's Quit item on ⌘Q, its action
//!                   sent as a press of ⌘Q sends it
//!                   (`danywhere_platform::menu_quit`)
//!   work on|off     holds or ends a piece of work beside dictations
//!                   (`AppWork`), which keeps an install back as a
//!                   dictation does (`DictationGate`)
//!
//! and, for a dictation's run (`scripts/dictation-run.ts`), where a script
//! can't press a real key or grant a permission:
//!
//!   skip_accessibility  onboarding's "Continue without Accessibility"
//!                   (the command `skip_accessibility_permission`)
//!   shortcuts       the page's `initialize_shortcuts` once the
//!                   permissions are there, which a start leaves to the
//!                   page where macOS doesn't grant the microphone
//!   defaults        answers the defaults' values, the hold time and
//!                   whether the workflow that applies holds back what is
//!                   typed as JSON (`values`, `hold_threshold_ms`,
//!                   `forward_typed_keys`)
//!   set <field> <json>  `set_profile_value` in the defaults, as a
//!                   settings page changes a value
//!   keys            answers what the shortcut backend registered now
//!   key down|up <combination>  a press or release of the binding
//!                   registered on that combination now, through the
//!                   shortcut handler (`shortcut::door`; handy-keys is
//!                   played in memory while the door is open)
//!   press <combination> <ms>  a press of that combination held <ms>
//!                   (1 to 600000) by the door itself, then its release:
//!                   a press's length is the script's, not the time the
//!                   door takes to look at two commands (every `EVERY`,
//!                   later on a busy computer), which would make a tap a
//!                   hold; answers JSON with `pressed`, `released` (`Ok`
//!                   or `Err`: Escape's release finds nothing once it
//!                   cancelled) and `down_ms`, `up_ms` (wall clock)
//!   phase           answers the coordinator's phase as JSON (`idle`,
//!                   `phase`), so a case can tell the app is at rest
//!   cancel          the coordinator's cancel, as Escape or the tray's
//!                   Cancel hands it over
//!   end_released_in_processing <combination>  a press of that
//!                   combination, released as soon as the coordinator's
//!                   phase is Processing (5 s at most); answers the phase
//!                   the release came in as JSON (`phase`)
//!   type <n>        n ordinary keys typed now, into "Forward Typed Keys"'
//!                   sluice, which the door plays in memory
//!                   (`shortcut::door::sluice`); counted, never named
//!   end_typing <combination> <n>  a press of that combination, n keys
//!                   typed once the coordinator's phase is past the
//!                   recording (5 s at most), then its release; answers
//!                   the phase they were typed in
//!   paste memory|system  a dictation's paste noted in the state instead
//!                   of sent (`memory`), or sent again
//!   forward_typed_keys on|off  every end of every workflow appends what
//!                   was typed, or none; answers whether it can work here
//!
//! and, for the window's way through a replaced package's restart that
//! doesn't come (`scripts/` has no runner of it; the run on a Mac with a
//! screen is a script of the card's):
//!
//!   window_show     shows the settings window as DanyWhere shows it by
//!                   itself, in front and with the focus
//!   restart_window  takes the settings window off the screen and asks it,
//!                   as the restart does, then gives it back as a restart
//!                   that doesn't come does (with the focus only where it
//!                   had it); answers JSON with `was_shown`, `had_focus`
//!                   and `unsaved_or_unknown`
//!
//! The door's keys add lines of their own: `sluice` (`said`: each change
//! of the sluice in memory) and `paste` (`part`, with numbers only).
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

use danywhere_core::transcription_coordinator::{DictationPhase, TranscriptionCoordinator};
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Load(InstallWhen),
    Quit,
    Terminate,
    Work(bool),
    SkipAccessibility,
    Shortcuts,
    Defaults,
    Set { field: String, value: Value },
    Keys,
    Key { combination: String, down: bool },
    Press { combination: String, held: Duration },
    Phase,
    Cancel,
    EndReleasedInProcessing { combination: String },
    Type { keys: usize },
    EndTyping { combination: String, keys: usize },
    PasteInMemory(bool),
    ForwardTypedKeys(bool),
    WindowShow,
    RestartWindow,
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
        ["skip_accessibility"] => Ok(Command::SkipAccessibility),
        ["shortcuts"] => Ok(Command::Shortcuts),
        ["defaults"] => Ok(Command::Defaults),
        ["keys"] => Ok(Command::Keys),
        ["phase"] => Ok(Command::Phase),
        ["window_show"] => Ok(Command::WindowShow),
        ["restart_window"] => Ok(Command::RestartWindow),
        ["cancel"] => Ok(Command::Cancel),
        ["end_released_in_processing", combination] => Ok(Command::EndReleasedInProcessing {
            combination: (*combination).to_string(),
        }),
        ["type", keys] => Ok(Command::Type { keys: count(keys)? }),
        ["end_typing", combination, keys] => Ok(Command::EndTyping {
            combination: (*combination).to_string(),
            keys: count(keys)?,
        }),
        ["paste", "memory"] => Ok(Command::PasteInMemory(true)),
        ["paste", "system"] => Ok(Command::PasteInMemory(false)),
        ["forward_typed_keys", "on"] => Ok(Command::ForwardTypedKeys(true)),
        ["forward_typed_keys", "off"] => Ok(Command::ForwardTypedKeys(false)),
        ["key", edge @ ("down" | "up"), combination] => Ok(Command::Key {
            combination: (*combination).to_string(),
            down: *edge == "down",
        }),
        ["press", combination, ms] => Ok(Command::Press {
            combination: (*combination).to_string(),
            held: held_for(ms)?,
        }),
        ["set", field, _, ..] => {
            // The value is the rest of the text after the field, spaces and all.
            let rest = text.trim_start().strip_prefix("set").unwrap_or_default();
            let rest = rest.trim_start().strip_prefix(*field).unwrap_or_default();
            let value = serde_json::from_str(rest.trim())
                .map_err(|error| format!("set {field}: no JSON value: {error}"))?;
            Ok(Command::Set {
                field: (*field).to_string(),
                value,
            })
        }
        _ => Err(format!("unknown command {text:?}")),
    }
}

/// A number of keys, 1 to 100.
fn count(text: &str) -> Result<usize, String> {
    match text.parse::<usize>() {
        Ok(n) if (1..=100).contains(&n) => Ok(n),
        _ => Err(format!("{text:?} is no number of keys from 1 to 100")),
    }
}

/// How long a press is held, 1 ms to 10 minutes.
fn held_for(text: &str) -> Result<Duration, String> {
    match text.parse::<u64>() {
        Ok(ms) if (1..=600_000).contains(&ms) => Ok(Duration::from_millis(ms)),
        _ => Err(format!("{text:?} is no time held from 1 to 600000 ms")),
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
    // The keys follow the backend from its first registration on.
    let noted_in = dir.clone();
    crate::shortcut::door::open(
        app,
        std::sync::Arc::new(move |kind: &str, fields: Value| record_in(&noted_in, kind, fields)),
    );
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
        Command::SkipAccessibility => {
            let reset = crate::commands::skip_accessibility_permission(app.clone());
            Ok(format!("without Accessibility; reset: {reset:?}"))
        }
        Command::Shortcuts => crate::commands::initialize_shortcuts(app.clone())
            .map(|()| "shortcuts initialized".into()),
        Command::Defaults => {
            let settings = crate::settings_store::get_settings(app);
            Ok(json!({
                "hold_threshold_ms": settings.hold_threshold_ms,
                "forward_typed_keys": crate::coordinator_effects::keys_now(app)
                    .workflow
                    .is_some_and(|kept| kept.holds_typed()),
                "values": danywhere_core::profiles::default_values(&settings),
            })
            .to_string())
        }
        Command::Set { field, value } => crate::commands::profile_values::set_profile_value(
            app.clone(),
            danywhere_core::profile_layers::Scope::Defaults,
            field.clone(),
            value,
        )
        .map(|()| format!("{field} set in the defaults")),
        Command::Keys => Ok(crate::shortcut::door::listed(app)),
        Command::Key { combination, down } => crate::shortcut::door::key(app, &combination, down),
        Command::Press { combination, held } => {
            let down_ms = now_ms();
            let pressed = crate::shortcut::door::key(app, &combination, true)?;
            std::thread::sleep(held);
            let up_ms = now_ms();
            let released = crate::shortcut::door::key(app, &combination, false);
            Ok(json!({
                "pressed": pressed,
                "released": released,
                "down_ms": down_ms,
                "up_ms": up_ms,
            })
            .to_string())
        }
        Command::Phase => app
            .try_state::<TranscriptionCoordinator>()
            .map(|coordinator| phase_answer(coordinator.phase()))
            .ok_or_else(|| "no coordinator yet".to_string()),
        Command::Cancel => {
            let coordinator = app
                .try_state::<TranscriptionCoordinator>()
                .ok_or("no coordinator yet")?;
            // Every way to cancel hands the coordinator this command.
            coordinator.cancel();
            Ok("cancel sent".into())
        }
        Command::EndReleasedInProcessing { combination } => {
            end_released_in_processing(app, &combination)
        }
        Command::Type { keys } => crate::shortcut::door::type_keys(app, keys),
        Command::EndTyping { combination, keys } => {
            let coordinator = app
                .try_state::<TranscriptionCoordinator>()
                .ok_or("no coordinator yet")?;
            let pressed = crate::shortcut::door::key(app, &combination, true)?;
            let seen = past_the_recording(&coordinator);
            let typed = crate::shortcut::door::type_keys(app, keys);
            let released = crate::shortcut::door::key(app, &combination, false);
            Ok(json!({
                "pressed": pressed,
                "typed": typed,
                "released": released,
                "phase": format!("{seen:?}"),
            })
            .to_string())
        }
        Command::PasteInMemory(in_memory) => {
            crate::shortcut::door::set_paste_in_memory(app, in_memory)
        }
        Command::ForwardTypedKeys(on) => {
            let platform = danywhere_core::append_text::KeyPlatform::current();
            crate::settings_store::update_settings(app, |settings| {
                danywhere_core::workflow::stored::at_every_end(settings, on, platform);
                Ok(())
            })?;
            let availability = tauri::async_runtime::block_on(
                crate::commands::text_output::get_typed_keys_availability(app.clone()),
            );
            Ok(json!({ "on": on, "availability": availability }).to_string())
        }
        Command::Load(when) => {
            // The same command the window calls.
            crate::commands::updates::load_update(app.clone(), when, None)
                .map(|started| format!("started: {started}"))
        }
        Command::Quit => {
            danywhere_core::quit::asked(&crate::app_ports::quit::AppQuits(app));
            Ok("quitting".into())
        }
        Command::Terminate => terminate(app),
        Command::WindowShow => {
            crate::app_ports::main_window::show_main_window_by_app(app);
            Ok("shown".into())
        }
        Command::RestartWindow => {
            let shut = crate::app_ports::package_replaced::window_round(app);
            Ok(json!({
                "was_shown": shut.was_shown,
                "had_focus": shut.had_focus,
                "unsaved_or_unknown": shut.unsaved_or_unknown,
            })
            .to_string())
        }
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

/// How long `end_released_in_processing` waits for the phase Processing.
const PROCESSING_WITHIN: Duration = Duration::from_secs(5);

/// The door's `end_released_in_processing`: presses `combination`, and
/// releases it as soon as the coordinator's phase is Processing, or once
/// that is past or didn't come within [`PROCESSING_WITHIN`]; the phase the
/// release came in.
fn end_released_in_processing(app: &AppHandle, combination: &str) -> Result<String, String> {
    let coordinator = app
        .try_state::<TranscriptionCoordinator>()
        .ok_or("no coordinator yet")?;
    let pressed = crate::shortcut::door::key(app, combination, true)?;
    let seen = past_the_recording(&coordinator);
    let released = crate::shortcut::door::key(app, combination, false);
    Ok(json!({
        "pressed": pressed,
        "released": released,
        "phase": format!("{seen:?}"),
        "processing": matches!(seen, DictationPhase::Processing { .. }),
    })
    .to_string())
}

/// The coordinator's phase once it is past the recording an end's press
/// ended (Recording still, or Starting: the end hasn't reached it yet), or
/// after [`PROCESSING_WITHIN`].
fn past_the_recording(coordinator: &TranscriptionCoordinator) -> DictationPhase {
    let until = std::time::Instant::now() + PROCESSING_WITHIN;
    let mut seen = coordinator.phase();
    while matches!(
        seen,
        DictationPhase::Recording { .. } | DictationPhase::Starting
    ) && std::time::Instant::now() < until
    {
        std::thread::sleep(Duration::from_millis(1));
        seen = coordinator.phase();
    }
    seen
}

/// The answer to `phase`: whether the app is at rest, and the phase as
/// the log writes it.
fn phase_answer(phase: DictationPhase) -> String {
    json!({
        "idle": phase == DictationPhase::Idle,
        "phase": format!("{phase:?}"),
    })
    .to_string()
}

/// The app menu's Quit, as a press of ⌘Q sends it: from AppKit's run loop,
/// never from inside the event loop's handler that runs this task, where
/// the `terminate:` of Tauri's own menu would wait for ever on the lock tao
/// holds there.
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
    fn the_phase_says_whether_the_app_is_at_rest() {
        use danywhere_core::transcription_coordinator::DictationPhase;
        let idle: Value = serde_json::from_str(&phase_answer(DictationPhase::Idle)).unwrap();
        assert_eq!(idle, json!({ "idle": true, "phase": "Idle" }));
        let recording: Value = serde_json::from_str(&phase_answer(DictationPhase::Recording {
            locked: true,
            shown: true,
        }))
        .unwrap();
        assert_eq!(recording["idle"], json!(false));
        assert_eq!(
            recording["phase"],
            json!("Recording { locked: true, shown: true }")
        );
        let inserting: Value =
            serde_json::from_str(&phase_answer(DictationPhase::Inserting)).unwrap();
        assert_eq!(inserting["idle"], json!(false));
    }

    #[test]
    fn the_dictation_run_s_commands_are_read() {
        assert_eq!(
            parse("skip_accessibility\n"),
            Ok(Command::SkipAccessibility)
        );
        assert_eq!(parse(" shortcuts"), Ok(Command::Shortcuts));
        assert_eq!(parse("defaults"), Ok(Command::Defaults));
        assert_eq!(parse("keys"), Ok(Command::Keys));
        assert_eq!(parse("phase\n"), Ok(Command::Phase));
        assert_eq!(parse(" cancel "), Ok(Command::Cancel));
        assert_eq!(
            parse("key down ctrl+space\n"),
            Ok(Command::Key {
                combination: "ctrl+space".into(),
                down: true
            })
        );
        assert_eq!(
            parse("key  up\tescape"),
            Ok(Command::Key {
                combination: "escape".into(),
                down: false
            })
        );
        assert_eq!(
            parse("press ctrl+space 80\n"),
            Ok(Command::Press {
                combination: "ctrl+space".into(),
                held: Duration::from_millis(80)
            })
        );
        assert_eq!(
            parse(" press\tescape  600000"),
            Ok(Command::Press {
                combination: "escape".into(),
                held: Duration::from_secs(600)
            })
        );
        for refused in [
            "press ctrl+space 0",
            "press ctrl+space 600001",
            "press ctrl+space -5",
            "press ctrl+space 80ms",
            "press ctrl+space",
        ] {
            assert!(parse(refused).is_err(), "{refused}");
        }
        assert_eq!(
            parse("set hold_keys [{\"id\": \"alone\", \"shortcut\": \"ctrl+alt+h\"}]\n"),
            Ok(Command::Set {
                field: "hold_keys".into(),
                value: json!([{ "id": "alone", "shortcut": "ctrl+alt+h" }]),
            })
        );
        assert_eq!(
            parse("set hold_threshold_ms 300"),
            Ok(Command::Set {
                field: "hold_threshold_ms".into(),
                value: json!(300),
            })
        );
    }

    #[test]
    fn the_typed_keys_commands_are_read() {
        assert_eq!(parse("type 3\n"), Ok(Command::Type { keys: 3 }));
        assert_eq!(
            parse(" end_typing  ctrl+alt+e 2"),
            Ok(Command::EndTyping {
                combination: "ctrl+alt+e".into(),
                keys: 2
            })
        );
        assert_eq!(
            parse("end_released_in_processing ctrl+space"),
            Ok(Command::EndReleasedInProcessing {
                combination: "ctrl+space".into()
            })
        );
        assert_eq!(parse("paste memory"), Ok(Command::PasteInMemory(true)));
        assert_eq!(parse("paste system"), Ok(Command::PasteInMemory(false)));
        assert_eq!(
            parse("forward_typed_keys on"),
            Ok(Command::ForwardTypedKeys(true))
        );
        assert_eq!(
            parse("forward_typed_keys off"),
            Ok(Command::ForwardTypedKeys(false))
        );
    }

    #[test]
    fn the_window_s_commands_are_read() {
        assert_eq!(parse(" window_show\n"), Ok(Command::WindowShow));
        assert_eq!(parse("restart_window"), Ok(Command::RestartWindow));
        assert!(parse("restart_window now").is_err());
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "load",
            "load later",
            "quit now",
            "LOAD NOW",
            "work",
            "key",
            "key down",
            "key press ctrl+space",
            "key down ctrl + space",
            "set",
            "set hold_keys",
            "set hold_keys [",
            "keys now",
            "type",
            "type 0",
            "type 101",
            "type two",
            "end_typing ctrl+alt+e",
            "end_typing ctrl+alt+e -1",
            "end_released_in_processing",
            "paste",
            "paste clipboard",
            "forward_typed_keys",
            "forward_typed_keys yes",
        ] {
            assert!(parse(text).is_err(), "{text:?} was taken");
        }
    }

    #[test]
    fn a_line_is_one_json_object_with_kind_pid_and_time() {
        let text = line(
            "load",
            42,
            7,
            json!({ "load": UpdateLoad::Looking { when: danywhere_core::updates::install::InstallWhen::AtQuit } }),
        );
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
