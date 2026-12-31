//! DanyWhere: the keys of the debug builds' door
//! (`app_ports::update_install::drive`), in a **debug build only**: a
//! scripted run presses a combination as the shortcut backend would report
//! it, where no real key can be sent (macOS, where a script can't grant
//! Accessibility; `scripts/dictation-run.ts`).
//!
//! While the door is open, handy-keys is played in memory ([`memory`],
//! [`MemoryBackend`]): its registrations are kept there, no event tap or
//! keyboard hook is made, so the app runs with handy-keys as with
//! Accessibility although macOS doesn't grant it, and a press goes through
//! handy-keys' rules (plain or tap-through, the hold time, paused while a
//! recording shows) into the shortcut handler, with handy-keys' own log
//! line of the event. Tauri's shortcuts stay the system's.
//!
//! Every backend the app makes is wrapped ([`wrap`]), so the door knows
//! what is registered now, under which binding id and which combination
//! ([`Registrations`]). A press or a release of a combination goes to the
//! binding registered on it and only then: a combination nothing is
//! registered on is refused, as the system would hand nothing on. A
//! Tauri shortcut's enters the shortcut handler where the backend's own
//! callback enters it (`handler::handle_shortcut_event`), with Tauri's
//! spelling of the combination and the combination to wait for its main
//! key by (`main_key`). What it leaves out: the system's own hot key or
//! keyboard hook and what it does to other keys, and a tapped
//! tap-through key handed on to the application.
//!
//! "Forward Typed Keys" holds its keys in handy-keys' sluice, which has no
//! keyboard here either: the door plays it in memory too ([`sluice`]), and
//! types keys into it by their number only (`type <n>`). Where the door
//! is asked to (`paste memory`), a dictation's paste, the text an end key
//! appends and its key presses are noted instead of sent ([`paste_noted`]),
//! since macOS grants a scripted run no Accessibility to paste with. Each
//! change of the sluice and each paste is a line of the door's state
//! (`sluice`, `paste`), with numbers only, never a text or a key's name.

pub(crate) mod memory;
pub(crate) mod sluice;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use log::{debug, info, warn};

use tauri::{AppHandle, Manager};

use super::backend::ShortcutBackend;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};
use danywhere_core::workflow::registration::by_state::How;

/// One binding the backend has registered now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Registered {
    pub(crate) id: String,
    pub(crate) combination: String,
    pub(crate) implementation: KeyboardImplementation,
}

/// What the backends have registered now, by binding id.
#[derive(Debug, Clone, Default)]
pub(crate) struct Registrations(Arc<Mutex<BTreeMap<String, Registered>>>);

impl Registrations {
    fn with<T>(&self, f: impl FnOnce(&mut BTreeMap<String, Registered>) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// `binding` was registered with `implementation`.
    pub(crate) fn registered(
        &self,
        binding: &ShortcutBinding,
        implementation: KeyboardImplementation,
    ) {
        self.with(|map| {
            map.insert(
                binding.id.clone(),
                Registered {
                    id: binding.id.clone(),
                    combination: binding.current_binding.clone(),
                    implementation,
                },
            )
        });
    }

    /// `binding` was let go of.
    pub(crate) fn unregistered(&self, binding: &ShortcutBinding) {
        self.with(|map| map.remove(&binding.id));
    }

    /// Every binding registered now, in the order of their ids.
    pub(crate) fn all(&self) -> Vec<Registered> {
        self.with(|map| map.values().cloned().collect())
    }

    /// The bindings registered now on `combination`, however it is written
    /// (`key_sides::identical_press`).
    pub(crate) fn on(&self, combination: &str) -> Vec<Registered> {
        self.with(|map| {
            map.values()
                .filter(|registered| {
                    danywhere_core::key_sides::identical_press(&registered.combination, combination)
                })
                .cloned()
                .collect()
        })
    }
}

/// A backend whose registrations the door follows.
pub(crate) struct Tracked {
    inner: Box<dyn ShortcutBackend>,
    seen: Registrations,
}

impl ShortcutBackend for Tracked {
    fn implementation(&self) -> KeyboardImplementation {
        self.inner.implementation()
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.register_as(binding, How::ByName)
    }

    fn register_as(&self, binding: &ShortcutBinding, how: How) -> Result<(), String> {
        self.inner.register_as(binding, how)?;
        self.seen.registered(binding, self.inner.implementation());
        Ok(())
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        let result = self.inner.unregister(binding);
        if result.is_ok() {
            self.seen.unregistered(binding);
        }
        result
    }

    fn let_go(&self, last: &ShortcutBinding) {
        self.inner.let_go(last);
    }

    fn validate(&self, raw: &str) -> Result<(), String> {
        self.inner.validate(raw)
    }
}

/// `backend`, followed by `seen`; "None" registers nothing and stays as it
/// is.
pub(crate) fn tracked(
    backend: Box<dyn ShortcutBackend>,
    seen: &Registrations,
) -> Box<dyn ShortcutBackend> {
    if backend.implementation() == KeyboardImplementation::None {
        return backend;
    }
    Box::new(Tracked {
        inner: backend,
        seen: seen.clone(),
    })
}

/// `backend`, followed by the door where it is open.
pub(crate) fn wrap(app: &AppHandle, backend: Box<dyn ShortcutBackend>) -> Box<dyn ShortcutBackend> {
    match app.try_state::<Registrations>() {
        Some(seen) => tracked(backend, seen.inner()),
        None => backend,
    }
}

/// Writes one line of the door's state: its kind and its fields.
pub(crate) type Noter = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

/// handy-keys in memory, as the app keeps it while the door is open.
pub(crate) struct DoorKeys {
    keys: memory::Keys,
    /// Started in handy-keys' place (`handy_keys::start`).
    started: AtomicBool,
    /// "Forward Typed Keys"' sluice; its notes are written under its lock,
    /// so they stand in the order of its changes.
    sluice: Mutex<sluice::Sluice>,
    /// Whether a paste is noted instead of sent (`paste memory`).
    paste_in_memory: AtomicBool,
    note: Noter,
}

/// Opens the door's keys: from now on the backends are followed, and
/// handy-keys is played in memory. Before the first registration
/// (`shortcut::register_at_start`). `note` writes a line of the door's
/// state.
pub(crate) fn open(app: &AppHandle, note: Noter) {
    app.manage(Registrations::default());
    // Reports go to a thread of their own, as handy-keys' manager thread
    // hands its events on: the handler never runs under the keys' lock.
    let (tx, rx) = std::sync::mpsc::channel::<memory::Reported>();
    let tx = Mutex::new(tx);
    let keys = memory::Keys::new(Arc::new(move |reported| {
        let _ = tx
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(reported);
    }));
    let handler_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("door-handy-keys".into())
        .spawn(move || {
            for reported in rx {
                hand_on(&handler_app, reported);
            }
        });
    if let Err(error) = spawned {
        warn!("Updates: no thread for the try-out's door's keys: {error}");
        return;
    }
    app.manage(DoorKeys {
        keys,
        started: AtomicBool::new(false),
        sluice: Mutex::new(sluice::Sluice::new(
            danywhere_core::typed_keys::HOLD_WITHOUT_WORD,
        )),
        paste_in_memory: AtomicBool::new(false),
        note,
    });
}

/// What handy-keys' manager thread does with an event: its log line, then
/// the handler.
fn hand_on(app: &AppHandle, reported: memory::Reported) {
    match reported {
        memory::Reported::Plain {
            id,
            combination,
            down,
        } => {
            debug!(
                "handy-keys event: binding={id}, hotkey={combination}, state={}",
                if down { "Pressed" } else { "Released" }
            );
            super::handler::handle_shortcut_event(
                app,
                &id,
                &combination,
                down,
                Instant::now(),
                None,
            );
        }
        memory::Reported::Tap {
            id,
            combination,
            phase,
        } => {
            if danywhere_core::tapped_key_log::key_event_logged(Some(phase)) {
                debug!("handy-keys event: binding={id}, hotkey={combination}, state={phase:?}");
            }
            super::handler::handle_tap_through_event(app, &id, &combination, phase, Instant::now());
        }
    }
}

/// Whether the door plays handy-keys in memory.
pub(crate) fn memory_open(app: &AppHandle) -> bool {
    app.try_state::<DoorKeys>().is_some()
}

/// Starts the keys in memory in handy-keys' place and registers through
/// `register`; whether the door did (else the real manager starts).
pub(crate) fn start_handy_keys(
    app: &AppHandle,
    register: &mut dyn FnMut(&dyn ShortcutBackend),
) -> bool {
    let Some(keys) = app.try_state::<DoorKeys>() else {
        return false;
    };
    let backend = wrap(app, Box::new(MemoryBackend::new(app)));
    register(backend.as_ref());
    keys.started.store(true, Ordering::SeqCst);
    info!(
        "handy-keys shortcuts initialized in memory, for the try-out's door (a debug build only)"
    );
    true
}

/// Whether the keys in memory were started in handy-keys' place.
pub(crate) fn handy_keys_started(app: &AppHandle) -> bool {
    app.try_state::<DoorKeys>()
        .is_some_and(|keys| keys.started.load(Ordering::SeqCst))
}

impl DoorKeys {
    /// Runs `change` on the sluice and notes what it changed, under its
    /// lock.
    fn sluice<T>(
        &self,
        change: impl FnOnce(&mut sluice::Sluice, Instant) -> (T, Vec<sluice::Noted>),
    ) -> T {
        let mut sluice = self.sluice.lock().unwrap_or_else(PoisonError::into_inner);
        let (answer, noted) = change(&mut sluice, Instant::now());
        for one in noted {
            (self.note)("sluice", serde_json::json!({ "said": one.words() }));
        }
        answer
    }
}

/// `handy_keys::sluice` for the sluice in memory: runs `op` there where
/// the door plays handy-keys, else gives it back for handy-keys' own.
pub(crate) fn sluice_op_or_back(
    app: &AppHandle,
    op: super::handy_keys::SluiceOp,
) -> Option<super::handy_keys::SluiceOp> {
    let Some(keys) = app.try_state::<DoorKeys>() else {
        return Some(op);
    };
    if !keys.started.load(Ordering::SeqCst) {
        return Some(op);
    }
    keys.sluice(|s, now| ((), run_on(s, op, now)));
    None
}

/// Runs `op` on the sluice in memory, as `handy_keys` does on the real one;
/// what it changed.
fn run_on(
    s: &mut sluice::Sluice,
    op: super::handy_keys::SluiceOp,
    now: Instant,
) -> Vec<sluice::Noted> {
    use super::handy_keys::SluiceOp;
    match op {
        SluiceOp::Close { .. } => s.close(now),
        SluiceOp::Refresh => s.refresh(now),
        SluiceOp::Release(release, typed) => s.release(release, typed, now),
        SluiceOp::OpenAll => s.open_all(now),
        SluiceOp::State(reply) => {
            let (state, noted) = s.state(now);
            let _ = reply.send(Some(state));
            noted
        }
        // The sluice in memory holds whatever the focus: it has no gate.
        SluiceOp::Gate(reply) => {
            let _ = reply.send(None);
            Vec::new()
        }
    }
}

/// The door's `type <n>`: `keys` ordinary keys typed now, into the sluice
/// in memory.
pub(crate) fn type_keys(app: &AppHandle, keys: usize) -> Result<String, String> {
    let door = app
        .try_state::<DoorKeys>()
        .ok_or("the door's keys aren't open")?;
    let noted = door.sluice(|s, now| {
        let noted = s.type_keys(keys, now);
        (noted.clone(), noted)
    });
    Ok(noted
        .iter()
        .map(|n| n.words())
        .collect::<Vec<_>>()
        .join(", "))
}

/// The door's `paste memory|system`: whether a dictation's paste is noted
/// instead of sent from now on.
pub(crate) fn set_paste_in_memory(app: &AppHandle, in_memory: bool) -> Result<String, String> {
    let door = app
        .try_state::<DoorKeys>()
        .ok_or("the door's keys aren't open")?;
    door.paste_in_memory.store(in_memory, Ordering::SeqCst);
    Ok(if in_memory {
        "pastes are noted, not sent"
    } else {
        "pastes are sent"
    }
    .into())
}

/// What a dictation's way of inserting does, where the door notes it
/// instead (`paste memory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pasted {
    /// The text, with what its end key appends in the same paste
    /// (`append_chars`, 0 for none).
    Text { chars: usize, append_chars: usize },
    /// What the end key appends, apart from the text.
    Append { chars: usize },
    /// The end key's key presses.
    Keys { count: usize },
}

/// Notes `pasted` where the door pastes in memory; whether it did (the
/// caller then sends nothing).
pub(crate) fn paste_noted(app: &AppHandle, pasted: Pasted) -> bool {
    let Some(door) = app.try_state::<DoorKeys>() else {
        return false;
    };
    if !door.paste_in_memory.load(Ordering::SeqCst) {
        return false;
    }
    let fields = match pasted {
        Pasted::Text {
            chars,
            append_chars,
        } => serde_json::json!({ "part": "text", "chars": chars, "append_chars": append_chars }),
        Pasted::Append { chars } => serde_json::json!({ "part": "append", "chars": chars }),
        Pasted::Keys { count } => serde_json::json!({ "part": "keys", "count": count }),
    };
    // Under the sluice's lock, so a paste and the sluice's changes stand
    // in the order they happened.
    door.sluice(|_, _| {
        (door.note)("paste", fields);
        ((), Vec::new())
    });
    true
}

/// `handy_keys::set_tap_through_paused` for the keys in memory.
pub(crate) fn set_tap_through_paused(app: &AppHandle, paused: bool) {
    if let Some(keys) = app.try_state::<DoorKeys>() {
        keys.keys.set_paused(paused);
    }
}

/// `handy_keys::hold_time_changed` for the keys in memory.
pub(crate) fn hold_time_changed(app: &AppHandle, hold: Duration) {
    if let Some(keys) = app.try_state::<DoorKeys>() {
        keys.keys.set_hold(hold);
    }
}

/// handy-keys as a [`ShortcutBackend`], in memory: registers as handy-keys
/// would on this computer (`handy_keys::held_back_for`).
pub(crate) struct MemoryBackend {
    app: AppHandle,
}

impl MemoryBackend {
    pub(crate) fn new(app: &AppHandle) -> Self {
        Self { app: app.clone() }
    }

    fn keys(&self) -> Result<memory::Keys, String> {
        self.app
            .try_state::<DoorKeys>()
            .map(|keys| keys.keys.clone())
            .ok_or_else(|| "the door's keys aren't open".to_string())
    }
}

impl ShortcutBackend for MemoryBackend {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::HandyKeys
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.register_as(binding, How::ByName)
    }

    fn register_as(&self, binding: &ShortcutBinding, how: How) -> Result<(), String> {
        let hold = super::handy_keys::held_back_for(&self.app, binding, how)?;
        self.keys()?
            .register(&binding.id, &binding.current_binding, hold)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.keys()?.unregister(&binding.id);
        Ok(())
    }
}

/// What the backend hands the handler for `registered`: the hotkey's
/// spelling, and the combination its release waits for the main key by.
pub(crate) fn as_reported(registered: &Registered) -> Result<(String, Option<String>), String> {
    match registered.implementation {
        KeyboardImplementation::Tauri => {
            Ok(super::tauri_impl::reported_as(&registered.combination))
        }
        KeyboardImplementation::HandyKeys => Ok((registered.combination.clone(), None)),
        KeyboardImplementation::None => Err("no backend registers anything".into()),
    }
}

/// The door's press (`down`) or release of `combination`: to the binding
/// registered on it now, through the shortcut handler; what it went to.
pub(crate) fn key(app: &AppHandle, combination: &str, down: bool) -> Result<String, String> {
    let seen = app
        .try_state::<Registrations>()
        .ok_or("the door's keys aren't open")?;
    let on = seen.on(combination);
    let [registered] = on.as_slice() else {
        return Err(if on.is_empty() {
            format!("nothing is registered on {combination} now")
        } else {
            format!(
                "{} bindings are registered on {combination}: {:?}",
                on.len(),
                on.iter().map(|r| r.id.as_str()).collect::<Vec<_>>()
            )
        });
    };
    if registered.implementation == KeyboardImplementation::HandyKeys {
        let keys = app
            .try_state::<DoorKeys>()
            .ok_or("the door's keys aren't open")?;
        let said = keys.keys.key(&registered.id, down)?;
        return Ok(format!(
            "{} {} ({}): {said}",
            if down { "pressed" } else { "released" },
            registered.id,
            registered.combination
        ));
    }
    let (hotkey, waits) = as_reported(registered)?;
    super::handler::handle_shortcut_event(
        app,
        &registered.id,
        &hotkey,
        down,
        Instant::now(),
        waits.as_deref(),
    );
    Ok(format!(
        "{} {} ({hotkey})",
        if down { "pressed" } else { "released" },
        registered.id
    ))
}

/// Every binding registered now, as one JSON array of objects with `id`
/// and `combination`.
pub(crate) fn listed(app: &AppHandle) -> String {
    let all = app
        .try_state::<Registrations>()
        .map(|seen| seen.all())
        .unwrap_or_default();
    serde_json::Value::Array(
        all.into_iter()
            .map(|r| serde_json::json!({ "id": r.id, "combination": r.combination }))
            .collect(),
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::super::backend::fake::{binding, CallLog, RecordingBackend};
    use super::super::handy_keys::SluiceOp;
    use super::*;
    use handy_keys::{Release, SluiceState};
    use std::ops::Bound;

    fn backend(implementation: KeyboardImplementation, log: &CallLog) -> Box<dyn ShortcutBackend> {
        Box::new(RecordingBackend::new(implementation, log))
    }

    #[test]
    fn a_registration_is_followed_until_it_is_let_go_of() {
        let (log, seen) = (CallLog::default(), Registrations::default());
        let tracked = tracked(backend(KeyboardImplementation::Tauri, &log), &seen);
        tracked
            .register(&binding("start_key:start", "ctrl+space"))
            .unwrap();
        tracked.register(&binding("cancel", "escape")).unwrap();
        assert_eq!(
            seen.all().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["cancel", "start_key:start"]
        );
        tracked.unregister(&binding("cancel", "escape")).unwrap();
        assert!(seen.on("escape").is_empty());
        // The backend did each call itself.
        assert_eq!(
            log.lines(),
            [
                "tauri: register start_key:start ctrl+space",
                "tauri: register cancel escape",
                "tauri: unregister cancel escape",
            ]
        );
    }

    #[test]
    fn a_refused_registration_is_not_followed_and_a_refused_release_stays() {
        let (log, seen) = (CallLog::default(), Registrations::default());
        let refusing = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
            .refusing_register("hold_key:alone")
            .refusing_unregister("start_key:start");
        let tracked = tracked(Box::new(refusing), &seen);
        assert!(tracked
            .register(&binding("hold_key:alone", "ctrl+alt+h"))
            .is_err());
        assert!(seen.on("ctrl+alt+h").is_empty());
        tracked
            .register(&binding("start_key:start", "ctrl+space"))
            .unwrap();
        assert!(tracked
            .unregister(&binding("start_key:start", "ctrl+space"))
            .is_err());
        assert_eq!(seen.on("ctrl+space").len(), 1);
    }

    #[test]
    fn a_combination_is_found_however_it_is_written_and_only_that_one() {
        let (log, seen) = (CallLog::default(), Registrations::default());
        let tracked = tracked(backend(KeyboardImplementation::Tauri, &log), &seen);
        tracked
            .register(&binding("start_key:start", "ctrl+space"))
            .unwrap();
        tracked
            .register(&binding("hold_key:alone", "ctrl+alt+h"))
            .unwrap();
        let found = seen.on("space+ctrl");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "start_key:start");
        assert_eq!(found[0].implementation, KeyboardImplementation::Tauri);
        assert!(seen.on("ctrl+shift+space").is_empty());
        assert!(seen.on("space").is_empty());
    }

    #[test]
    fn no_shortcuts_stay_untracked() {
        let (log, seen) = (CallLog::default(), Registrations::default());
        let none = tracked(backend(KeyboardImplementation::None, &log), &seen);
        none.register(&binding("start_key:start", "ctrl+space"))
            .unwrap();
        assert!(seen.all().is_empty());
    }

    /// Keys typed 0, 1, 2 and 3 s after the closing, 1, 2, 3 and 4 of them,
    /// then `op`: what went out by it, how many events are held after it, and
    /// what goes out at the opening.
    fn released(op: SluiceOp, begins: Instant) -> (Vec<String>, usize, Vec<String>) {
        let words = |noted: Vec<sluice::Noted>| noted.iter().map(|n| n.words()).collect();
        let after = begins + Duration::from_secs(4);
        let mut s = sluice::Sluice::new(Duration::from_secs(10));
        let close = SluiceOp::Close {
            switch_keys: Vec::new(),
        };
        run_on(&mut s, close, begins);
        for (keys, second) in (1..).zip(0..4) {
            s.type_keys(keys, begins + Duration::from_secs(second));
        }
        let went = words(run_on(&mut s, op, after));
        let (reply, state) = std::sync::mpsc::channel();
        run_on(&mut s, SluiceOp::State(reply), after);
        let Ok(Some(SluiceState::Closed { held })) = state.recv() else {
            panic!("the sluice stays closed");
        };
        (went, held, words(run_on(&mut s, SluiceOp::OpenAll, after)))
    }

    #[test]
    fn an_end_that_throws_away_what_was_typed_throws_it_away_here_too() {
        let begins = Instant::now();
        let recording = (
            Bound::Excluded(begins),
            Bound::Included(begins + Duration::from_secs(2)),
        );
        assert_eq!(
            released(SluiceOp::Release(Release::Drop, recording), begins),
            (vec!["out 5 nowhere".into()], 10, vec!["out 5 all".into()])
        );
    }

    #[test]
    fn a_key_behind_what_was_typed_lets_it_out_first_here_too() {
        let begins = Instant::now();
        let until = |second| Bound::Included(begins + Duration::from_secs(second));
        assert_eq!(
            released(
                SluiceOp::Release(Release::Replay, (Bound::Unbounded, until(2))),
                begins
            ),
            (vec!["out 6 until".into()], 8, vec!["out 4 all".into()])
        );
    }

    #[test]
    fn a_release_of_nothing_changes_nothing() {
        let begins = Instant::now();
        let before = (Bound::Unbounded, Bound::Excluded(begins));
        for release in [Release::Drop, Release::Replay] {
            assert_eq!(
                released(SluiceOp::Release(release, before), begins),
                (Vec::new(), 20, vec!["out 10 all".into()])
            );
        }
        // Nor does one on an open sluice, which holds nothing.
        let mut open = sluice::Sluice::new(Duration::from_secs(10));
        open.type_keys(1, begins);
        let all = (Bound::Unbounded, Bound::Unbounded);
        let op = SluiceOp::Release(Release::Drop, all);
        assert!(run_on(&mut open, op, begins).is_empty());
    }

    #[test]
    fn each_backend_reports_as_its_callback_does() {
        let tauri = Registered {
            id: "start_key:start".into(),
            combination: "ctrl+space".into(),
            implementation: KeyboardImplementation::Tauri,
        };
        let (hotkey, waits) = as_reported(&tauri).unwrap();
        assert_eq!(hotkey, "ctrl+space");
        assert_eq!(waits.as_deref(), Some("ctrl+space"));
        let handy = Registered {
            implementation: KeyboardImplementation::HandyKeys,
            ..tauri.clone()
        };
        assert_eq!(
            as_reported(&handy).unwrap(),
            ("ctrl+space".to_string(), None)
        );
        let none = Registered {
            implementation: KeyboardImplementation::None,
            ..tauri
        };
        assert!(as_reported(&none).is_err());
    }
}
