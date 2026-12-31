//! Handy-keys based keyboard shortcut implementation
//!
//! This module provides an alternative to Tauri's global-shortcut plugin
//! using the handy-keys library for more control over keyboard events.
//!
//! ## Architecture
//!
//! The implementation uses a dedicated manager thread that owns the `HotkeyManager`:
//!
//! ```text
//! ┌─────────────────┐     commands      ┌──────────────────────┐
//! │   Main Thread   │ ───────────────▶ │   Manager Thread     │
//! │                 │   (via channel)   │                      │
//! │ - register()    │                   │ - owns HotkeyManager │
//! │ - unregister()  │                   │ - polls for events   │
//! └─────────────────┘                   │ - dispatches actions │
//!                                       └──────────────────────┘
//! ```
//!
//! This design ensures thread-safety since `HotkeyManager` is only accessed
//! from a single thread. Commands (register/unregister) are sent via an mpsc
//! channel and responses are synchronously awaited.
//!
//! ## Recording Mode
//!
//! For UI key capture, a separate `KeyboardListener` is created on-demand and
//! polled from a dedicated recording thread. Events are emitted to the frontend
//! via Tauri's event system.

use handy_keys::{Hotkey, HotkeyEvent, HotkeyId, HotkeyManager, HotkeyState, KeyboardListener};
use log::{debug, error, info, warn};
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::ops::Bound;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use crate::settings_store::get_settings;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::dictation_state::DictationState;
use danywhere_core::key_combo::registration::{key_registration, KeyRegistration};
use danywhere_core::key_reports::{NOTICED_MS, TAKEN_EVERY_MS};
use danywhere_core::notices::{ShortcutsFailure, ShortcutsFailureKind};
use danywhere_core::own_keys::OwnKeys;
use danywhere_core::settings;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};
use danywhere_core::transcription_coordinator::{DecidedBy, TapThroughPhase};
use danywhere_core::workflow::registration::by_state::How;

use super::backend::{ShortcutBackend, Unregistered};
use super::handler::{handle_shortcut_event, handle_tap_through_event};

/// DanyWhere: a hotkey registered with the manager, under the binding it
/// stands for.
struct Registered {
    binding_id: String,
    hotkey_string: String,
    /// Registered tap-through (its press may reach the app).
    tap_through: bool,
}

/// Commands that can be sent to the hotkey manager thread
pub(crate) enum ManagerCommand {
    Register {
        binding_id: String,
        hotkey_string: String,
        /// DanyWhere: registered tap-through with this hold time
        /// (`key_combo::registration`), else as a plain hotkey.
        tap_through: Option<Duration>,
        response: Sender<Result<(), String>>,
    },
    /// DanyWhere: the hold time changed; the tap-through hotkeys register
    /// again with it.
    SetHoldTime(Duration),
    /// DanyWhere: a recording shows (or no longer does): tap-through pauses
    /// (`HotkeyManager::set_tap_through_paused`).
    SetTapThroughPaused(bool),
    /// DanyWhere: "Forward typed keys" (`shortcut::typed_keys`).
    Sluice(SluiceOp),
    Unregister {
        binding_id: String,
        response: Sender<Result<(), String>>,
        /// DanyWhere: told once the shortcut is off, on the manager's
        /// thread ([`answer_unregister`]).
        done: WhenDone,
    },
    Shutdown,
}

/// DanyWhere: what runs once handy-keys' thread carried out an
/// unregistration whose caller gave up waiting for it
/// ([`unregister_through`]): on that thread right after it, so after
/// everything that thread reported of the shortcut before; or at once on
/// the caller's thread, where it is done already. Nothing waits for it.
#[derive(Clone, Default)]
pub(crate) struct WhenDone(Arc<Mutex<Carried>>);

/// Where an unregistration of [`WhenDone`] is.
#[derive(Default)]
enum Carried {
    /// Not carried out yet, and nothing to run.
    #[default]
    Pending,
    /// Not carried out yet; runs once it is.
    Then(Box<dyn FnOnce() + Send>),
    /// Carried out.
    Done,
}

impl WhenDone {
    fn lock(&self) -> std::sync::MutexGuard<'_, Carried> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The unregistration is carried out: runs what waits for it, outside
    /// the lock.
    fn done(&self) {
        let then = match std::mem::replace(&mut *self.lock(), Carried::Done) {
            Carried::Then(then) => Some(then),
            Carried::Pending | Carried::Done => None,
        };
        if let Some(then) = then {
            then();
        }
    }

    /// Runs `then` once the unregistration is carried out: at once where it
    /// is, outside the lock.
    fn then(&self, then: Box<dyn FnOnce() + Send>) {
        let now = {
            let mut done = self.lock();
            match &*done {
                Carried::Done => Some(then),
                Carried::Pending | Carried::Then(_) => {
                    *done = Carried::Then(then);
                    None
                }
            }
        };
        if let Some(then) = now {
            then();
        }
    }
}

/// DanyWhere: the ledger of DanyWhere's own keys, where the app has one.
fn own_keys_of(app: &AppHandle) -> Option<OwnKeys> {
    app.try_state::<DictationState>()
        .map(|state| state.own_keys().clone())
}

/// DanyWhere: hands each report waiting in handy-keys' queue (`next`) to
/// `handle`, in their order, and then tells the ledger `own` that
/// everything handy-keys heard before the look that found the queue empty
/// was handed on (`OwnKeys::all_heard_until`): while a report's action
/// waits, the reports behind it wait too, and our own modifiers among them
/// still count as ours when they come. One that `comes_before` it goes first.
pub(crate) fn report_waiting<E>(
    mut next: impl FnMut() -> Option<E>,
    comes_before: impl Fn(&E, &E) -> bool,
    mut handle: impl FnMut(E),
    own: Option<&OwnKeys>,
) {
    let mut behind = None;
    loop {
        let looked = Instant::now();
        let Some(event) = behind.take().or_else(&mut next) else {
            return own.map_or((), |own| own.all_heard_until(looked));
        };
        behind = next();
        if let Some(first) = behind.take_if(|behind| comes_before(behind, &event)) {
            handle(first);
        }
        handle(event);
    }
}

/// DanyWhere: whether `press` made the key of `tap` one, and so came before it.
fn made_it_a_tap(press: &HotkeyEvent, tap: &HotkeyEvent) -> bool {
    (tap.state, press.state) == (HotkeyState::Tapped, HotkeyState::Pressed)
        && press.id != tap.id
        && press.at <= tap.at + Duration::from_millis(NOTICED_MS)
        && DecidedBy::chosen() == DecidedBy::Rules
}

/// DanyWhere: while handy-keys' thread runs; at its end, however it ends,
/// the ledger hears that no queue says how far it heard any more
/// (`OwnKeys::heard_without_queue`).
struct HeardThroughQueue(AppHandle);

impl Drop for HeardThroughQueue {
    fn drop(&mut self) {
        if let Some(own) = own_keys_of(&self.0) {
            own.heard_without_queue();
        }
    }
}

/// DanyWhere: what runs once handy-keys' thread carried out the release
/// [`register_through`] sends after a registration given up on, which may
/// come after that thread matched the person's press of the shortcut
/// again: the ledger `own` hears that the shortcut on `combination`
/// stepped aside (`OwnKeys::stepped_aside`), so the release of such a
/// press reaches the coordinator, and `follow` has the shortcuts' thread
/// register again what is wanted (`profile_sync::sync_now`), so the
/// shortcut doesn't stay off until the next pass.
pub(crate) fn after_late_release(
    own: Option<OwnKeys>,
    combination: String,
    follow: impl FnOnce() + Send + 'static,
) -> Box<dyn FnOnce() + Send> {
    Box::new(move || {
        if let Some(own) = own {
            own.stepped_aside(|stepped| stepped == combination);
        }
        follow();
    })
}

/// DanyWhere: handy-keys' thread answers an unregistration with `result`:
/// what waits for it being carried out runs first, where it was.
pub(crate) fn answer_unregister(
    result: Result<(), String>,
    response: Sender<Result<(), String>>,
    done: WhenDone,
) {
    match &result {
        Ok(()) => done.done(),
        Err(error) => debug!("handy-keys: an unregistration failed, nothing told: {error}"),
    }
    let _ = response.send(result);
}

/// DanyWhere: what "Forward typed keys" asks of handy-keys' sluice
/// (`shortcut::typed_keys`). macOS, Linux and Windows; elsewhere the library refuses
/// and nothing happens.
pub(crate) enum SluiceOp {
    /// Start holding, with the rule 280: commands wait in order, a click and
    /// these window switches send what is held first.
    Close { switch_keys: Vec<String> },
    /// Still at work.
    Refresh,
    /// Let out, or throw away, what was typed within a time, and go on
    /// holding the rest.
    Release(handy_keys::Release, (Bound<Instant>, Bound<Instant>)),
    /// Let everything out.
    OpenAll,
    /// Whether it holds, or still sends what it let out, and how many events
    /// it holds; `None` where it can't say.
    State(Sender<Option<handy_keys::SluiceState>>),
    /// Its gate, which the caller keeps open while no password field has
    /// the focus (Linux); `None` where the library has none.
    Gate(Sender<Option<Arc<handy_keys::SluiceGate>>>),
}

/// State for the handy-keys shortcut manager
pub struct HandyKeysState {
    /// DanyWhere: for the hold time a tap-through registration takes.
    app: AppHandle,
    /// Channel to send commands to the manager thread (wrapped in Mutex for Sync)
    command_sender: Mutex<Sender<ManagerCommand>>,
    /// Handle to the manager thread (wrapped in Mutex for Sync, allows proper join on drop)
    thread_handle: Mutex<Option<JoinHandle<()>>>,
    /// Recording listener for UI key capture (only active during recording)
    recording_listener: Mutex<Option<KeyboardListener>>,
    /// Flag indicating if we're in recording mode
    is_recording: AtomicBool,
    /// The binding ID being recorded (if any)
    recording_binding_id: Mutex<Option<String>>,
    /// Flag to stop recording loop
    recording_running: Arc<AtomicBool>,
}

/// Key event sent to frontend during recording mode
/// (`src/hooks/useShortcutCapture.ts`)
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct HandyKeysEvent {
    /// Currently pressed modifier keys
    pub modifiers: Vec<String>,
    /// The key that was pressed (if any)
    pub key: Option<String>,
    /// Whether this is a key down event
    pub is_key_down: bool,
    /// The full hotkey string (e.g., "option+space")
    pub hotkey_string: String,
}

impl HandyKeysEvent {
    /// DanyWhere: `key_event` as the field that records a shortcut hears it.
    fn of(key_event: &handy_keys::KeyEvent) -> Self {
        Self {
            modifiers: modifiers_to_strings(key_event.modifiers),
            key: key_event.key.map(|k| k.to_string().to_lowercase()),
            is_key_down: key_event.is_key_down,
            // DanyWhere: with a main key, either side of each modifier
            // (`key_sides`).
            hotkey_string: key_event
                .as_hotkey()
                .ok()
                .and_then(to_core)
                .map(|hotkey| {
                    danywhere_core::key_sides::recorded_string(hotkey, KeyPlatform::current())
                })
                .unwrap_or_default(),
        }
    }
}

impl HandyKeysState {
    /// Create a new HandyKeysState
    pub fn new(app: AppHandle) -> Result<Self, ShortcutsFailure> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ManagerCommand>();

        // Start the manager thread
        let app_clone = app.clone();
        // Create the manager here rather than inside the thread so a startup
        // failure (e.g. missing Accessibility permission) reaches the caller,
        // which can then fall back to the Tauri implementation.
        let manager = HotkeyManager::new_with_blocking().map_err(|e| {
            ShortcutsFailure::new(
                failure_kind(&e),
                format!("Failed to create HotkeyManager: {e}"),
            )
        })?;
        let thread_handle = thread::spawn(move || {
            Self::manager_thread(cmd_rx, app_clone, manager);
        });

        Ok(Self {
            app,
            command_sender: Mutex::new(cmd_tx),
            thread_handle: Mutex::new(Some(thread_handle)),
            recording_listener: Mutex::new(None),
            is_recording: AtomicBool::new(false),
            recording_binding_id: Mutex::new(None),
            recording_running: Arc::new(AtomicBool::new(false)),
        })
    }

    /// The main manager thread - owns the HotkeyManager and processes commands
    fn manager_thread(cmd_rx: Receiver<ManagerCommand>, app: AppHandle, manager: HotkeyManager) {
        info!("handy-keys manager thread started");
        // DanyWhere: the ledger hears how far this thread handed on what
        // handy-keys reported, until it ends (`report_waiting`).
        let _heard = HeardThroughQueue(app.clone());

        // Maps binding IDs to HotkeyIds and hotkey strings
        let mut binding_to_hotkey: HashMap<String, HotkeyId> = HashMap::new();
        let mut hotkey_to_binding: HashMap<HotkeyId, Registered> = HashMap::new();

        loop {
            // Check for hotkey events (non-blocking)
            let own = own_keys_of(&app);
            report_waiting(
                || manager.try_recv(),
                made_it_a_tap,
                |event| {
                    if let Some(registered) = hotkey_to_binding.get(&event.id) {
                        // DanyWhere: a tap-through key's press and tap are a key
                        // typed as such until its hold; they leave no line
                        // (`tapped_key_log`).
                        if danywhere_core::tapped_key_log::key_event_logged(
                            registered
                                .tap_through
                                .then(|| tap_through_phase(event.state)),
                        ) {
                            debug!(
                                "handy-keys event: binding={}, hotkey={}, state={:?}",
                                registered.binding_id, registered.hotkey_string, event.state
                            );
                        }
                        if registered.tap_through {
                            handle_tap_through_event(
                                &app,
                                &registered.binding_id,
                                &registered.hotkey_string,
                                tap_through_phase(event.state),
                                event.at,
                            );
                        } else {
                            let is_pressed = event.state == HotkeyState::Pressed;
                            handle_shortcut_event(
                                &app,
                                &registered.binding_id,
                                &registered.hotkey_string,
                                is_pressed,
                                // Of the clock of what is typed, which the
                                // sluice lets out up to such a moment.
                                event.at,
                                // The library reports a release only when the
                                // combination's main key goes up.
                                None,
                            );
                        }
                    }
                },
                own.as_ref(),
            );

            // Check for commands (non-blocking with timeout)
            let next = std::time::Duration::from_millis(TAKEN_EVERY_MS);
            match cmd_rx.recv_timeout(next) {
                Ok(cmd) => match cmd {
                    ManagerCommand::Register {
                        binding_id,
                        hotkey_string,
                        tap_through,
                        response,
                    } => {
                        let result = Self::do_register(
                            &manager,
                            &mut binding_to_hotkey,
                            &mut hotkey_to_binding,
                            &binding_id,
                            &hotkey_string,
                            tap_through,
                        );
                        let _ = response.send(result);
                    }
                    ManagerCommand::SetHoldTime(hold_time) => {
                        Self::re_register_tap_through(
                            &manager,
                            &mut binding_to_hotkey,
                            &mut hotkey_to_binding,
                            hold_time,
                        );
                    }
                    ManagerCommand::SetTapThroughPaused(paused) => {
                        debug!("handy-keys tap-through paused: {paused}");
                        manager.set_tap_through_paused(paused);
                    }
                    ManagerCommand::Sluice(op) => Self::sluice_op(&manager, op),
                    ManagerCommand::Unregister {
                        binding_id,
                        response,
                        done,
                    } => {
                        let result = Self::do_unregister(
                            &manager,
                            &mut binding_to_hotkey,
                            &mut hotkey_to_binding,
                            &binding_id,
                        );
                        answer_unregister(result, response, done);
                    }
                    ManagerCommand::Shutdown => {
                        info!("handy-keys manager thread shutting down");
                        break;
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // No command, continue
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    info!("Command channel disconnected, shutting down");
                    break;
                }
            }
        }

        info!("handy-keys manager thread stopped");
    }

    /// DanyWhere: runs one of "Forward typed keys"' requests on the sluice.
    fn sluice_op(manager: &HotkeyManager, op: SluiceOp) {
        use handy_keys::{Interrupt, Release, SluiceConfig};
        let result = match op {
            SluiceOp::Close { switch_keys } => {
                let switches: Vec<Hotkey> = switch_keys
                    .iter()
                    .filter_map(|key| key.parse().ok())
                    .collect();
                manager
                    .set_sluice_switch_keys(&switches)
                    .and_then(|()| {
                        manager.set_sluice_config(SluiceConfig {
                            max_hold: danywhere_core::typed_keys::HOLD_WITHOUT_WORD,
                            commands: Interrupt::Hold,
                            clicks: Interrupt::FlushFirst,
                            ..SluiceConfig::default()
                        })
                    })
                    .and_then(|()| {
                        // Linux: the typing tools' own keyboards pass, by the
                        // names DanyWhere knows them by (elsewhere ignored).
                        let own: Vec<String> = danywhere_platform::keyboards::OWN_KEYBOARDS
                            .iter()
                            .map(|name| name.to_string())
                            .collect();
                        manager.set_sluice_own_sources(&own)
                    })
                    .and_then(|()| manager.close_sluice())
            }
            SluiceOp::Refresh => manager.refresh_sluice(),
            SluiceOp::Release(release, typed) => manager.release_sluice(release, typed),
            SluiceOp::OpenAll => manager.open_sluice(Release::Replay),
            SluiceOp::State(reply) => {
                let _ = reply.send(manager.sluice_state().ok());
                Ok(())
            }
            SluiceOp::Gate(reply) => {
                let _ = reply.send(manager.sluice_gate().ok());
                Ok(())
            }
        };
        if let Err(e) = result {
            debug!("handy-keys sluice: {e}");
        }
    }

    /// Register a hotkey
    fn do_register(
        manager: &HotkeyManager,
        binding_to_hotkey: &mut HashMap<String, HotkeyId>,
        hotkey_to_binding: &mut HashMap<HotkeyId, Registered>,
        binding_id: &str,
        hotkey_string: &str,
        tap_through: Option<Duration>,
    ) -> Result<(), String> {
        let hotkey: Hotkey = hotkey_string
            .parse()
            .map_err(|e| format!("Failed to parse hotkey '{}': {}", hotkey_string, e))?;

        let id = match tap_through {
            Some(hold_time) => manager.register_tap_through(hotkey, hold_time),
            None => manager.register(hotkey),
        }
        .map_err(|e| format!("Failed to register hotkey: {}", e))?;

        binding_to_hotkey.insert(binding_id.to_string(), id);
        hotkey_to_binding.insert(
            id,
            Registered {
                binding_id: binding_id.to_string(),
                hotkey_string: hotkey_string.to_string(),
                tap_through: tap_through.is_some(),
            },
        );
        Ok(())
    }

    /// DanyWhere: registers every tap-through hotkey again with the new
    /// `hold_time` (the library keeps the one given at registration).
    fn re_register_tap_through(
        manager: &HotkeyManager,
        binding_to_hotkey: &mut HashMap<String, HotkeyId>,
        hotkey_to_binding: &mut HashMap<HotkeyId, Registered>,
        hold_time: Duration,
    ) {
        let tapping: Vec<(String, String)> = hotkey_to_binding
            .values()
            .filter(|registered| registered.tap_through)
            .map(|registered| {
                (
                    registered.binding_id.clone(),
                    registered.hotkey_string.clone(),
                )
            })
            .collect();
        for (binding_id, hotkey_string) in tapping {
            let result =
                Self::do_unregister(manager, binding_to_hotkey, hotkey_to_binding, &binding_id)
                    .and_then(|()| {
                        Self::do_register(
                            manager,
                            binding_to_hotkey,
                            hotkey_to_binding,
                            &binding_id,
                            &hotkey_string,
                            Some(hold_time),
                        )
                    });
            if let Err(e) = result {
                error!("Couldn't register '{binding_id}' again with hold time {hold_time:?}: {e}");
            }
        }
    }

    /// Unregister a hotkey
    fn do_unregister(
        manager: &HotkeyManager,
        binding_to_hotkey: &mut HashMap<String, HotkeyId>,
        hotkey_to_binding: &mut HashMap<HotkeyId, Registered>,
        binding_id: &str,
    ) -> Result<(), String> {
        if let Some(id) = binding_to_hotkey.remove(binding_id) {
            manager
                .unregister(id)
                .map_err(|e| format!("Failed to unregister hotkey: {}", e))?;
            hotkey_to_binding.remove(&id);
        }
        Ok(())
    }

    /// Start recording mode for a specific binding
    pub fn start_recording(
        &self,
        app: &AppHandle,
        binding_id: String,
    ) -> Result<(), ShortcutsFailure> {
        if self.is_recording.load(Ordering::SeqCst) {
            return Err("Already recording".into());
        }

        // Create a new keyboard listener for recording
        let listener = KeyboardListener::new().map_err(|e| {
            ShortcutsFailure::new(
                failure_kind(&e),
                format!("Failed to create keyboard listener: {}", e),
            )
        })?;

        {
            let mut recording = self
                .recording_listener
                .lock()
                .map_err(|_| "Failed to lock recording_listener")?;
            *recording = Some(listener);
        }
        {
            let mut binding = self
                .recording_binding_id
                .lock()
                .map_err(|_| "Failed to lock recording_binding_id")?;
            *binding = Some(binding_id);
        }

        self.is_recording.store(true, Ordering::SeqCst);
        self.recording_running.store(true, Ordering::SeqCst);

        // Start a thread to emit key events to the frontend
        let app_clone = app.clone();
        let recording_running = Arc::clone(&self.recording_running);
        thread::spawn(move || {
            Self::recording_loop(app_clone, recording_running);
        });

        debug!("Started handy-keys recording mode");
        Ok(())
    }

    /// Recording loop - emits key events to frontend during recording
    fn recording_loop(app: AppHandle, running: Arc<AtomicBool>) {
        while running.load(Ordering::SeqCst) {
            let event = {
                let state = match app.try_state::<HandyKeysState>() {
                    Some(s) => s,
                    None => break,
                };
                let listener = state.recording_listener.lock().ok();
                listener.as_ref().and_then(|l| l.as_ref()?.try_recv())
            };

            if let Some(key_event) = event {
                let frontend_event = HandyKeysEvent::of(&key_event);

                // Emit to frontend
                if let Err(e) = tauri_specta::Event::emit(&frontend_event, &app) {
                    error!("Failed to emit key event: {}", e);
                }
            } else {
                thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        debug!("Recording loop ended");
    }

    /// Stop recording mode
    pub fn stop_recording(&self) -> Result<(), String> {
        self.is_recording.store(false, Ordering::SeqCst);
        self.recording_running.store(false, Ordering::SeqCst);

        {
            let mut recording = self
                .recording_listener
                .lock()
                .map_err(|_| "Failed to lock recording_listener")?;
            *recording = None;
        }
        {
            let mut binding = self
                .recording_binding_id
                .lock()
                .map_err(|_| "Failed to lock recording_binding_id")?;
            *binding = None;
        }

        debug!("Stopped handy-keys recording mode");
        Ok(())
    }
}

impl Drop for HandyKeysState {
    fn drop(&mut self) {
        // Signal recording to stop
        self.recording_running.store(false, Ordering::SeqCst);
        self.is_recording.store(false, Ordering::SeqCst);

        // Send shutdown command
        if let Ok(sender) = self.command_sender.lock() {
            let _ = sender.send(ManagerCommand::Shutdown);
        }

        // Wait for the manager thread to finish
        if let Ok(mut handle) = self.thread_handle.lock() {
            if let Some(h) = handle.take() {
                let _ = h.join();
            }
        }
    }
}

/// DanyWhere: a started manager registers through its thread; at the
/// backend's start before the app keeps the state (`lifecycle::start`).
impl ShortcutBackend for HandyKeysState {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::HandyKeys
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.register_as(binding, How::ByName)
    }

    fn register_as(&self, binding: &ShortcutBinding, how: How) -> Result<(), String> {
        let tap_through = held_back_for(&self.app, binding, how)?;
        let app = self.app.clone();
        register_through(
            &self.command_sender,
            &binding.id,
            &binding.current_binding,
            tap_through,
            MANAGER_ANSWERS_WITHIN,
            after_late_release(
                own_keys_of(&self.app),
                binding.current_binding.clone(),
                move || {
                    // Not before the shortcuts' thread is there.
                    if app.try_state::<super::work::ShortcutWork>().is_some() {
                        super::profile_sync::sync_now(&app);
                    }
                },
            ),
        )
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.unregister_noting(binding).map(|_| ())
    }

    fn unregister_noting(&self, binding: &ShortcutBinding) -> Result<Unregistered, String> {
        unregister_through(&self.command_sender, &binding.id, MANAGER_ANSWERS_WITHIN)
    }
}

/// DanyWhere: how `binding` registers with handy-keys on this computer: as a
/// tap-through hotkey with the hold time (`Some`), plainly (`None`), or not
/// at all (the refusal). `how` says it where the run by the workflow's rules
/// decides (`workflow::registration::by_state`), else the binding's name
/// (`key_combo::registration`). The door's keys in memory go by it too
/// (`door::memory`).
pub(crate) fn held_back_for(
    app: &AppHandle,
    binding: &ShortcutBinding,
    how: How,
) -> Result<Option<Duration>, String> {
    match how {
        How::AtOnce => return Ok(None),
        How::HeldBack(ms) => return Ok(Some(Duration::from_millis(ms))),
        How::ByName => {}
    }
    let registration = key_registration(
        &binding.id,
        &binding.current_binding,
        KeyPlatform::current(),
        KeyboardImplementation::HandyKeys,
    );
    if let Some(refusal) = registration.refusal() {
        debug!(
            "Not registering '{}' ({}): {refusal}",
            binding.id, binding.current_binding
        );
        return Err(refusal.to_string());
    }
    Ok((registration == KeyRegistration::TapThrough)
        .then(|| Duration::from_millis(get_settings(app).hold_threshold_ms)))
}

/// DanyWhere: how long a registration waits for handy-keys' thread to
/// answer. That thread also runs the shortcuts' actions, which may wait for
/// another thread of ours meanwhile.
const MANAGER_ANSWERS_WITHIN: Duration = Duration::from_secs(3);

/// DanyWhere: the answer of handy-keys' thread to `what`, waited for at
/// most `limit`; the log says what was given up on.
fn manager_answer(
    answered: &Receiver<Result<(), String>>,
    limit: Duration,
    what: &str,
) -> Result<(), String> {
    super::work::wait_for(answered, limit, "handy-keys", what)
        .ok_or_else(|| format!("{NO_ANSWER}{what}"))?
}

/// DanyWhere: how an error of [`manager_answer`] begins where handy-keys'
/// thread didn't answer in time.
pub(crate) const NO_ANSWER: &str = "handy-keys didn't answer: ";

/// DanyWhere: whether a registration's `error` says it was given up on,
/// handy-keys' thread not answering in time, rather than refused.
pub(crate) fn gave_up(error: &str) -> bool {
    error.starts_with(NO_ANSWER)
}

/// DanyWhere: has handy-keys' thread register `hotkey_string` as
/// `binding_id`, waiting at most `limit` for its answer. A registration
/// given up on is still in that thread's queue and would be carried out
/// later behind the caller's back, who counts it as failed (an Escape kept
/// registered that way would swallow every Escape); a release of the same
/// id goes right after it, so in the end it isn't registered either, and
/// `after_release` runs once that thread carried it out
/// ([`after_late_release`]). The line about it is the caller's, which may
/// hold its lines (`danywhere_core::tapped_key_log`); that thread can't know.
pub(crate) fn register_through(
    sender: &Mutex<Sender<ManagerCommand>>,
    binding_id: &str,
    hotkey_string: &str,
    tap_through: Option<Duration>,
    limit: Duration,
    after_release: Box<dyn FnOnce() + Send>,
) -> Result<(), String> {
    // A clone: nobody who tells that thread something waits for its answer
    // here (`tell_through`).
    let sender = sender
        .lock()
        .map_err(|_| "Failed to lock command_sender")?
        .clone();
    let (tx, rx) = mpsc::channel();
    sender
        .send(ManagerCommand::Register {
            binding_id: binding_id.to_string(),
            hotkey_string: hotkey_string.to_string(),
            tap_through,
            response: tx,
        })
        .map_err(|_| "Failed to send register command")?;
    let answer = manager_answer(&rx, limit, &format!("register {binding_id}"));
    if answer.is_ok() {
        let held_back = tap_through.map_or_else(String::new, |hold_time| {
            format!(" (tap-through, hold time {hold_time:?})")
        });
        debug!("Registered handy-keys shortcut: {binding_id} -> {hotkey_string}{held_back}");
    }
    if matches!(&answer, Err(e) if gave_up(e)) {
        let (tx, _not_waited_for) = mpsc::channel();
        let done = WhenDone::default();
        done.then(after_release);
        if sender
            .send(ManagerCommand::Unregister {
                binding_id: binding_id.to_string(),
                response: tx,
                done,
            })
            .is_ok()
        {
            warn!(
                "handy-keys: letting go of {binding_id} again once its late registration is done"
            );
        }
    }
    answer
}

/// DanyWhere: has handy-keys' thread let go of `binding_id`, waiting at
/// most `limit` for its answer. A release given up on is on its way
/// ([`Unregistered::OnItsWay`]): the queue keeps the order, so a
/// registration asked for after it comes after it, and until that thread
/// comes to it, it still reports what the person did with the shortcut
/// before, which whoever needs to know when it is off hears of through
/// [`WhenDone`].
pub(crate) fn unregister_through(
    sender: &Mutex<Sender<ManagerCommand>>,
    binding_id: &str,
    limit: Duration,
) -> Result<Unregistered, String> {
    let sender = sender
        .lock()
        .map_err(|_| "Failed to lock command_sender")?
        .clone();
    let (tx, rx) = mpsc::channel();
    let done = WhenDone::default();
    sender
        .send(ManagerCommand::Unregister {
            binding_id: binding_id.to_string(),
            response: tx,
            done: done.clone(),
        })
        .map_err(|_| "Failed to send unregister command")?;
    match manager_answer(&rx, limit, &format!("unregister {binding_id}")) {
        Err(e) if gave_up(&e) => {
            warn!("handy-keys: {binding_id} counts as let go of, its release is on its way");
            Ok(Unregistered::OnItsWay(Box::new(move |then| {
                done.then(then)
            })))
        }
        answer => answer.map(|()| {
            debug!("Unregistered handy-keys shortcut: {binding_id}");
            Unregistered::Off
        }),
    }
}

/// DanyWhere: handy-keys as a [`ShortcutBackend`], through the manager the
/// app keeps; fails with "HandyKeysState not initialized" while there is
/// none.
pub(crate) struct HandyKeysBackend {
    app: AppHandle,
}

impl HandyKeysBackend {
    pub(crate) fn new(app: &AppHandle) -> Self {
        Self { app: app.clone() }
    }
}

impl ShortcutBackend for HandyKeysBackend {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::HandyKeys
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.register_as(binding, How::ByName)
    }

    fn register_as(&self, binding: &ShortcutBinding, how: How) -> Result<(), String> {
        let state = self
            .app
            .try_state::<HandyKeysState>()
            .ok_or("HandyKeysState not initialized")?;
        state.register_as(binding, how)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        let state = self
            .app
            .try_state::<HandyKeysState>()
            .ok_or("HandyKeysState not initialized")?;
        state.unregister(binding)
    }

    fn unregister_noting(&self, binding: &ShortcutBinding) -> Result<Unregistered, String> {
        let state = self
            .app
            .try_state::<HandyKeysState>()
            .ok_or("HandyKeysState not initialized")?;
        state.unregister_noting(binding)
    }
}

/// Convert handy-keys Modifiers to a list of strings. DanyWhere: a modifier
/// is named where either side of it is held: handy-keys reports the side,
/// and `CTRL` and the like are both sides together, which `contains` asks
/// for.
fn modifiers_to_strings(modifiers: handy_keys::Modifiers) -> Vec<String> {
    let mut result = Vec::new();

    if modifiers.intersects(handy_keys::Modifiers::CTRL) {
        result.push("ctrl".to_string());
    }
    if modifiers.intersects(handy_keys::Modifiers::OPT) {
        #[cfg(target_os = "macos")]
        result.push("option".to_string());
        #[cfg(not(target_os = "macos"))]
        result.push("alt".to_string());
    }
    if modifiers.intersects(handy_keys::Modifiers::SHIFT) {
        result.push("shift".to_string());
    }
    if modifiers.intersects(handy_keys::Modifiers::CMD) {
        #[cfg(target_os = "macos")]
        result.push("command".to_string());
        #[cfg(not(target_os = "macos"))]
        result.push("super".to_string());
    }
    if modifiers.intersects(handy_keys::Modifiers::FN) {
        result.push("fn".to_string());
    }

    result
}

/// DanyWhere: what handy-keys reported for a tap-through hotkey
/// (`HotkeyManager::register_tap_through`), as the coordinator takes it.
fn tap_through_phase(state: HotkeyState) -> TapThroughPhase {
    match state {
        HotkeyState::Pressed => TapThroughPhase::Pressed,
        HotkeyState::Held => TapThroughPhase::Held,
        HotkeyState::Released => TapThroughPhase::Released,
        HotkeyState::Tapped => TapThroughPhase::Tapped,
    }
}

/// DanyWhere: a combination handy-keys reported, as the core's copy of its
/// types (`key_combo`): the same modifier bits, the key by its name. `None`
/// only for a key the copy doesn't know, which the tests below rule out.
fn to_core(hotkey: Hotkey) -> Option<danywhere_core::key_combo::Hotkey> {
    let key = match hotkey.key {
        Some(key) => Some(
            key.to_string()
                .parse::<danywhere_core::key_combo::Key>()
                .ok()?,
        ),
        None => None,
    };
    Some(danywhere_core::key_combo::Hotkey {
        modifiers: danywhere_core::key_combo::Modifiers::from_bits_retain(hotkey.modifiers.bits()),
        key,
    })
}

impl HandyKeysState {
    /// DanyWhere: tells the manager thread without waiting for it, so the
    /// coordinator's thread never waits on the keyboard's.
    fn tell(&self, command: ManagerCommand) {
        tell_through(&self.command_sender, command);
    }
}

/// DanyWhere: sends `command` to handy-keys' thread through `sender`
/// without waiting for its answer ([`HandyKeysState::tell`]).
fn tell_through(sender: &Mutex<Sender<ManagerCommand>>, command: ManagerCommand) {
    match sender.lock() {
        Ok(sender) => {
            if sender.send(command).is_err() {
                warn!("handy-keys manager thread is gone");
            }
        }
        Err(_) => warn!("Failed to lock command_sender"),
    }
}

/// DanyWhere: whether a recording shows, so tap-through pauses meanwhile
/// (`transcription_coordinator::PhaseChange::recording_shown`). Nothing
/// without a running manager.
pub(crate) fn set_tap_through_paused(app: &AppHandle, paused: bool) {
    if let Some(state) = app.try_state::<HandyKeysState>() {
        state.tell(ManagerCommand::SetTapThroughPaused(paused));
    }
    #[cfg(debug_assertions)]
    super::door::set_tap_through_paused(app, paused);
}

/// DanyWhere: hands "Forward typed keys"' request to the manager thread;
/// whether a manager runs to take it.
pub(crate) fn sluice(app: &AppHandle, op: SluiceOp) -> bool {
    // DanyWhere: a debug build's door plays the sluice in memory
    // (`door::sluice`).
    #[cfg(debug_assertions)]
    let op = match super::door::sluice_op_or_back(app, op) {
        Some(op) => op,
        None => return true,
    };
    match app.try_state::<HandyKeysState>() {
        Some(state) => {
            state.tell(ManagerCommand::Sluice(op));
            true
        }
        None => false,
    }
}

/// DanyWhere: the hold time is now `ms`; the tap-through hotkeys take it.
/// Nothing without a running manager.
/// Nor where the run by the rules says each key's own (`by_state`): its next
/// list has them.
pub(crate) fn hold_time_changed(app: &AppHandle, ms: u64) {
    let standing = super::profile_sync::kept_workflows(app).standing();
    if standing.keys().is_some() {
        return;
    }
    if let Some(state) = app.try_state::<HandyKeysState>() {
        state.tell(ManagerCommand::SetHoldTime(Duration::from_millis(ms)));
    }
    #[cfg(debug_assertions)]
    super::door::hold_time_changed(app, Duration::from_millis(ms));
}

/// DanyWhere: starts the manager; `register` registers the start shortcuts
/// with it before the app keeps it (`lifecycle::start`). Fails when the
/// manager can't start (e.g. without Accessibility).
pub(super) fn start(
    app: &AppHandle,
    register: &mut dyn FnMut(&dyn ShortcutBackend),
) -> Result<(), ShortcutsFailure> {
    // DanyWhere: a debug build's door plays handy-keys in memory, with no
    // event tap and so without Accessibility (`door::memory`).
    #[cfg(debug_assertions)]
    let in_memory = super::door::start_handy_keys(app, register);
    #[cfg(not(debug_assertions))]
    let in_memory = false;
    if !in_memory {
        let state = HandyKeysState::new(app.clone())?;
        register(&state);
        app.manage(state);
    }
    // DanyWhere: "Forward typed keys" holds keys through this manager (or
    // the door's sluice in memory, `door::sluice`).
    if app
        .try_state::<Arc<super::typed_keys::AppTypedKeys>>()
        .is_none()
    {
        app.manage(super::typed_keys::AppTypedKeys::start(app));
    }
    if !in_memory {
        info!("handy-keys shortcuts initialized");
    }
    Ok(())
}

/// Starts recording a shortcut for `binding_id`; the work of the command
/// `start_handy_keys_recording` (`commands::shortcuts`).
pub fn start_recording_for(app: AppHandle, binding_id: String) -> Result<(), ShortcutsFailure> {
    let settings = get_settings(&app);
    if settings.keyboard_implementation != settings::KeyboardImplementation::HandyKeys {
        return Err("handy-keys is not the active keyboard implementation".into());
    }

    // While Secure Input is active the tap receives no KeyDown/KeyUp, so the
    // recorder would silently capture just the modifier and overwrite the
    // binding with it (issue #1578). Refuse instead; the frontend maps this
    // marker to a localized explanation, and the noted impact makes the
    // warning banner appear with the full story.
    if danywhere_platform::secure_input::is_enabled_now() {
        crate::app_ports::secure_input::note_recorder_blocked(&app);
        return Err(ShortcutsFailure::new(
            ShortcutsFailureKind::SecureInput,
            "secure-input-active",
        ));
    }

    let state = app
        .try_state::<HandyKeysState>()
        .ok_or("HandyKeysState not initialized")?;

    // Suspend every registered shortcut so a combo that overlaps an existing
    // binding can't fire it (or have its keys swallowed) mid-capture.
    super::suspend_all_shortcuts(&app)?;

    let result = state.start_recording(&app, binding_id);
    if result.is_err() {
        super::resume_all_shortcuts(&app);
    }
    result
}

/// Stops recording a shortcut; the work of the command
/// `stop_handy_keys_recording` (`commands::shortcuts`).
pub fn stop_recording_for(app: AppHandle) -> Result<(), String> {
    let settings = get_settings(&app);
    if settings.keyboard_implementation != settings::KeyboardImplementation::HandyKeys {
        return Err("handy-keys is not the active keyboard implementation".into());
    }

    let state = app
        .try_state::<HandyKeysState>()
        .ok_or("HandyKeysState not initialized")?;

    // Restore shortcuts from settings regardless of how recording ended.
    // A commit has already registered the new binding via change_binding;
    // re-registering it here fails cleanly and is ignored.
    let result = state.stop_recording();
    super::resume_all_shortcuts(&app);
    result
}

/// DanyWhere: what kind of failure handy-keys' `error` at its start is:
/// the keyboard the system keeps from it (Accessibility or Input
/// Monitoring on macOS, the input devices on Linux, which the person
/// grants), or anything else, which is ours.
pub(crate) fn failure_kind(error: &handy_keys::Error) -> ShortcutsFailureKind {
    use handy_keys::Error;
    match error {
        Error::AccessibilityNotGranted => ShortcutsFailureKind::NoKeyboardAccess,
        // macOS: the tap the system refuses without Accessibility or
        // Input Monitoring; a tap thread that ended is ours.
        Error::EventTapCreationFailed(why) if why.starts_with("Failed to create event tap") => {
            ShortcutsFailureKind::NoKeyboardAccess
        }
        Error::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied => {
            ShortcutsFailureKind::NoKeyboardAccess
        }
        // Linux: handy-keys says only in words that the input devices are
        // closed to this user (not in the group `input`), the one place
        // its error carries no kind of its own.
        Error::Platform(why)
            if why.contains("permission denied")
                || why.contains("/dev/uinput")
                || why.contains("no keyboard-capable input devices") =>
        {
            ShortcutsFailureKind::NoKeyboardAccess
        }
        _ => ShortcutsFailureKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// What is handed on of `waiting`, each the id of its shortcut, what the
    /// library says of it and how many µs after the first it says so.
    fn handed_on(waiting: &[(u32, HotkeyState, u64)]) -> Vec<(u32, HotkeyState)> {
        let first = Instant::now();
        let mut queue = waiting.iter().map(|(id, state, us)| HotkeyEvent {
            // Only the library makes one.
            id: serde_json::from_value((*id).into()).unwrap(),
            state: *state,
            at: first + Duration::from_micros(*us),
        });
        let mut handed_on = Vec::new();
        report_waiting(
            || queue.next(),
            made_it_a_tap,
            |event| handed_on.push((event.id.as_u32(), event.state)),
            None,
        );
        handed_on
    }

    /// DanyWhere: only the press that made another key a tap goes before that
    /// tap; everything else stays in the order it was reported in.
    #[test]
    fn the_press_that_made_a_key_a_tap_is_handed_on_before_it() {
        use HotkeyState::{Held, Pressed, Released, Tapped};
        let reversed = |two: &[(u32, HotkeyState, u64)]| {
            let handed_on = handed_on(two);
            assert_eq!(handed_on.len(), two.len());
            handed_on[0].0 != two[0].0 || handed_on[0].1 != two[0].1
        };
        assert!(reversed(&[(1, Tapped, 0), (2, Pressed, 0)]));
        assert!(reversed(&[(1, Tapped, 0), (2, Pressed, 1_000)]));
        assert!(!reversed(&[(1, Tapped, 0), (2, Pressed, 1_001)]));
        assert!(!reversed(&[(1, Tapped, 0)]));
        for other in [Held, Released, Tapped] {
            assert!(!reversed(&[(1, Tapped, 0), (2, other, 0)]), "{other:?}");
            let from_it = reversed(&[(1, other, 0), (2, Pressed, 0)]);
            assert_eq!(from_it, other == Tapped, "{other:?}");
        }
        // Its own next press noticed that its release was missed.
        assert!(!reversed(&[(1, Tapped, 0), (1, Pressed, 0)]));
        assert!(!reversed(&[(1, Pressed, 0), (2, Pressed, 0)]));
        // Three keys over each other, and what follows them.
        let all = [
            (1, Pressed, 0),
            (1, Tapped, 90_000),
            (2, Pressed, 90_010),
            (2, Tapped, 95_000),
            (3, Pressed, 95_020),
            (3, Released, 99_000),
        ];
        let first: Vec<_> = [0, 2, 1, 4, 3, 5].map(|at| all[at]).into();
        let first: Vec<_> = first.iter().map(|(id, state, _)| (*id, *state)).collect();
        assert_eq!(handed_on(&all), first);
        // The coordinator knows only the order the library says.
        DecidedBy::Coordinator.while_it_decides(|| {
            assert!(!reversed(&[(1, Tapped, 0), (2, Pressed, 0)]));
        });
    }

    /// DanyWhere: a keyboard the system keeps from handy-keys is the
    /// person's to grant (Accessibility or Input Monitoring on macOS, the
    /// input devices on Linux), so the window offers no report for it; a
    /// tap whose thread ended, or anything else, is ours.
    #[test]
    fn a_keyboard_the_system_keeps_from_handy_keys_is_the_person_s() {
        use handy_keys::Error;
        let theirs = [
            Error::AccessibilityNotGranted,
            Error::EventTapCreationFailed(
                "Failed to create event tap. Your terminal app may need accessibility \
                 permission in System Settings > Privacy & Security > Accessibility"
                    .to_string(),
            ),
            Error::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            Error::Platform(
                "permission denied opening 4 device node(s) under /dev/input. Reading \
                 keyboard events requires read access to these nodes"
                    .to_string(),
            ),
            Error::Platform(
                "hotkey blocking requires write access to /dev/uinput (non-blocked \
                 keystrokes are re-injected through it): Permission denied"
                    .to_string(),
            ),
            Error::Platform("no keyboard-capable input devices found under /dev/input".to_string()),
        ];
        for error in &theirs {
            assert_eq!(
                failure_kind(error),
                ShortcutsFailureKind::NoKeyboardAccess,
                "{error}"
            );
            assert_eq!(
                failure_kind(error).cause(),
                danywhere_core::notices::NoticeCause::Person
            );
        }
        let ours = [
            Error::EventTapCreationFailed("Event tap thread terminated unexpectedly".to_string()),
            Error::RunLoopSourceCreationFailed,
            Error::Platform("the sluice needs a blocking manager on macOS".to_string()),
            Error::Io(std::io::Error::other("broken pipe")),
        ];
        for error in &ours {
            assert_eq!(failure_kind(error), ShortcutsFailureKind::Other, "{error}");
        }
    }

    /// A keyboard's edge as handy-keys' listener reports it on every system:
    /// each modifier with its side, held or just pressed.
    fn heard(modifiers: &str, key: Option<&str>, is_key_down: bool) -> handy_keys::KeyEvent {
        handy_keys::KeyEvent {
            modifiers: modifiers
                .split('+')
                .filter(|name| !name.is_empty())
                .map(|name| name.parse::<handy_keys::Modifiers>().unwrap())
                .fold(handy_keys::Modifiers::empty(), |all, one| all | one),
            key: key.map(|key| key.parse().unwrap()),
            is_key_down,
            changed_modifier: None,
            at: std::time::Instant::now(),
            is_repeat: false,
        }
    }

    /// DanyWhere: a modifier held on one side is a modifier held, as every
    /// keyboard has it: with none named, the field takes ⌃Esc for the Escape
    /// that ends the recording of a shortcut, and keeps the old keys.
    #[test]
    fn a_recorded_key_names_a_modifier_held_on_either_side() {
        let alt = if cfg!(target_os = "macos") {
            "option"
        } else {
            "alt"
        };
        let win = if cfg!(target_os = "macos") {
            "command"
        } else {
            "super"
        };
        for (held, named) in [
            ("ctrl_left", vec!["ctrl"]),
            ("ctrl_right", vec!["ctrl"]),
            ("ctrl_left+ctrl_right", vec!["ctrl"]),
            ("alt_left", vec![alt]),
            ("alt_right", vec![alt]),
            ("shift_left", vec!["shift"]),
            ("shift_right", vec!["shift"]),
            ("super_left", vec![win]),
            ("super_right", vec![win]),
            ("fn", vec!["fn"]),
            ("ctrl_left+shift_right", vec!["ctrl", "shift"]),
            ("", vec![]),
        ] {
            assert_eq!(
                HandyKeysEvent::of(&heard(held, Some("escape"), true)).modifiers,
                named,
                "{held}"
            );
        }
    }

    /// One of the sequences `recorded_keys_cases.json` holds.
    #[derive(serde::Deserialize)]
    struct RecordedCase {
        name: String,
        /// What the keyboard's listener hears, and what the field is told.
        edges: Vec<RecordedEdge>,
        /// What the field stores; `None` where it keeps the old keys.
        stored: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct RecordedEdge {
        held: String,
        key: Option<String>,
        down: bool,
        event: serde_json::Value,
    }

    fn recorded_cases() -> Vec<RecordedCase> {
        serde_json::from_str(include_str!("recorded_keys_cases.json")).unwrap()
    }

    /// DanyWhere: what the field is told of each sequence is what the
    /// window's test plays to it (`src/components/settings/
    /// ShortcutInput.test.tsx`, by the same table), so neither side can
    /// assume what the other doesn't do.
    #[test]
    fn the_field_is_told_the_edges_its_test_plays() {
        for case in recorded_cases() {
            for (at, edge) in case.edges.iter().enumerate() {
                let told = HandyKeysEvent::of(&heard(&edge.held, edge.key.as_deref(), edge.down));
                assert_eq!(
                    serde_json::to_value(&told).unwrap(),
                    edge.event,
                    "{}, edge {at}",
                    case.name
                );
            }
        }
    }

    /// DanyWhere: what the field records for the cancel shortcut can be
    /// chosen and is stored, in the defaults and in a profile, on every
    /// system.
    #[test]
    fn the_cancel_shortcut_takes_what_the_field_records() {
        use danywhere_core::key_choice::{problem, KeysTaken};
        use danywhere_core::profile_layers::{set_entry, Scope};

        struct NobodyElse;
        impl KeysTaken for NobodyElse {
            fn taken_elsewhere(&self, _combination: &str) -> bool {
                false
            }
        }

        for case in recorded_cases() {
            let Some(keys) = case.stored else { continue };
            for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
                for implementation in [
                    KeyboardImplementation::HandyKeys,
                    KeyboardImplementation::Tauri,
                ] {
                    assert_eq!(
                        problem("cancel", &keys, platform, implementation, &NobodyElse),
                        None,
                        "{}",
                        case.name
                    );
                }
            }
            let mut settings = settings::get_default_settings();
            // What reads the keys for the field; Linux' factory choice is
            // the other one.
            settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
            danywhere_core::profiles::ensure_profiles(&mut settings);
            let work =
                danywhere_core::profiles::profile_for_test(&settings, "work", "Work", |_| {});
            settings.profiles.push(work);
            let mut cancel = settings.bindings["cancel"].clone();
            cancel.current_binding = keys.clone();
            let entry = serde_json::to_value(&cancel).unwrap();
            let in_profile = Scope::Profile {
                id: "work".to_string(),
            };
            for scope in [&in_profile, &Scope::Defaults] {
                set_entry(&mut settings, scope, "bindings", "cancel", entry.clone()).unwrap();
            }
            for bindings in [
                &settings.default_values.as_ref().unwrap().bindings,
                &settings.profiles[0].values.bindings,
            ] {
                assert_eq!(bindings["cancel"].current_binding, keys, "{}", case.name);
            }
        }
    }

    /// DanyWhere: a registration gives up on handy-keys' thread when it
    /// doesn't answer, as while it runs an action that waits for the
    /// thread that registers (a word list switched by its shortcut whose
    /// tray sync waited for the main thread).
    #[test]
    fn a_registration_gives_up_on_a_manager_that_doesnt_answer() {
        let (answer, answered) = mpsc::channel::<Result<(), String>>();
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = done.send(manager_answer(
                &answered,
                MANAGER_ANSWERS_WITHIN,
                "register transcribe",
            ));
        });
        let given_up = finished.recv_timeout(MANAGER_ANSWERS_WITHIN + Duration::from_secs(3));
        drop(answer);
        assert_eq!(
            given_up,
            Ok(Err(
                "handy-keys didn't answer: register transcribe".to_string()
            ))
        );
    }

    /// The ids a fake of handy-keys' thread holds registered.
    type Kept = std::sync::Arc<Mutex<std::collections::HashSet<String>>>;

    /// DanyWhere: a fake of handy-keys' thread that answers each
    /// registration and release `late` after it was asked for, and keeps
    /// what is registered as the real one does.
    fn late_manager(
        late: Duration,
    ) -> (Mutex<Sender<ManagerCommand>>, Kept, thread::JoinHandle<()>) {
        let (sender, commands) = mpsc::channel::<ManagerCommand>();
        let registered = std::sync::Arc::new(Mutex::new(std::collections::HashSet::new()));
        let kept = registered.clone();
        let thread = thread::spawn(move || {
            while let Ok(command) = commands.recv() {
                thread::sleep(late);
                match command {
                    ManagerCommand::Register {
                        binding_id,
                        response,
                        ..
                    } => {
                        kept.lock().unwrap().insert(binding_id);
                        let _ = response.send(Ok(()));
                    }
                    ManagerCommand::Unregister {
                        binding_id,
                        response,
                        done,
                    } => {
                        let known = kept.lock().unwrap().remove(&binding_id);
                        let result = if known {
                            Ok(())
                        } else {
                            Err(format!("'{binding_id}' isn't registered"))
                        };
                        answer_unregister(result, response, done);
                    }
                    _ => {}
                }
            }
        });
        (Mutex::new(sender), registered, thread)
    }

    /// DanyWhere: a registration handy-keys' thread answers only after the
    /// caller gave up on it doesn't stay registered behind the caller's
    /// back: the caller counts it as failed, and so it is in the end (an
    /// Escape kept registered would swallow every Escape and fail the next
    /// recording's).
    #[test]
    fn a_registration_given_up_on_doesnt_stay_registered() {
        let (sender, registered, thread) = late_manager(Duration::from_millis(300));
        let (told, is_told) = mpsc::channel();
        let kept = registered.clone();
        let given_up = register_through(
            &sender,
            "cancel",
            "escape",
            None,
            Duration::from_millis(50),
            Box::new(move || {
                let _ = told.send(kept.lock().unwrap().contains("cancel"));
            }),
        );
        assert!(given_up.is_err(), "the caller gave up: {given_up:?}");
        assert_eq!(
            is_told.recv_timeout(Duration::from_secs(3)),
            Ok(false),
            "what follows the release runs once it is done"
        );
        drop(sender);
        thread.join().unwrap();
        assert!(
            registered.lock().unwrap().is_empty(),
            "registered behind the caller's back: {:?}",
            registered.lock().unwrap()
        );
    }

    /// DanyWhere: a release handy-keys' thread answers only after the
    /// caller gave up on it is on its way, and is done in the end: what
    /// waits for it runs then, on that thread, and not before.
    #[test]
    fn a_release_given_up_on_is_on_its_way_until_it_is_done() {
        let (sender, registered, thread) = late_manager(Duration::from_millis(300));
        registered.lock().unwrap().insert("cancel".to_string());
        let released = unregister_through(&sender, "cancel", Duration::from_millis(50));
        let Ok(Unregistered::OnItsWay(when_off)) = released else {
            panic!("on its way");
        };
        let (told, is_told) = mpsc::channel();
        let kept = registered.clone();
        when_off(Box::new(move || {
            let _ = told.send(kept.lock().unwrap().contains("cancel"));
        }));
        assert_eq!(
            is_told.recv_timeout(Duration::from_secs(3)),
            Ok(false),
            "told once it is off"
        );
        drop(sender);
        thread.join().unwrap();
        assert!(registered.lock().unwrap().is_empty());
    }

    /// DanyWhere: what waits for an unregistration runs once it is done,
    /// and at once where it was done before it was handed over; once.
    #[test]
    fn what_waits_for_an_unregistration_runs_once_it_is_done() {
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = |count: &Arc<std::sync::atomic::AtomicUsize>| -> Box<dyn FnOnce() + Send> {
            let count = count.clone();
            Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
            })
        };
        let before = WhenDone::default();
        before.then(counted(&count));
        assert_eq!(count.load(Ordering::SeqCst), 0, "not before it is done");
        before.done();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        before.done();
        assert_eq!(count.load(Ordering::SeqCst), 1, "once");
        let after = WhenDone::default();
        after.done();
        after.then(counted(&count));
        assert_eq!(count.load(Ordering::SeqCst), 2, "at once where done");
        let (response, answered) = mpsc::channel();
        let failed = WhenDone::default();
        failed.then(counted(&count));
        answer_unregister(Err("refused".into()), response, failed);
        assert_eq!(answered.recv(), Ok(Err("refused".to_string())));
        assert_eq!(count.load(Ordering::SeqCst), 2, "not where it failed");
    }

    /// DanyWhere: telling handy-keys' thread something (tap-through paused
    /// at a recording's start and end, the hold time) never waits for a
    /// registration that waits for that thread's answer.
    #[test]
    fn telling_doesnt_wait_for_a_registration_waited_for() {
        let (sender, _registered, thread) = late_manager(Duration::from_millis(600));
        let sender = std::sync::Arc::new(sender);
        let registering = {
            let sender = sender.clone();
            thread::spawn(move || {
                register_through(
                    &sender,
                    "cancel",
                    "escape",
                    None,
                    Duration::from_secs(5),
                    Box::new(|| {}),
                )
            })
        };
        // The registration is sent and waits for its answer.
        thread::sleep(Duration::from_millis(100));
        let began = std::time::Instant::now();
        tell_through(&sender, ManagerCommand::SetTapThroughPaused(true));
        let took = began.elapsed();
        assert!(
            took < Duration::from_millis(200),
            "telling waited {took:?} for the registration"
        );
        assert_eq!(registering.join().unwrap(), Ok(()));
        drop(std::sync::Arc::into_inner(sender));
        thread.join().unwrap();
    }

    /// Every quoted name in the parser of the core's copy of a handy-keys
    /// type (`key_combo`), read from its source.
    fn names_in(source: &str, parser: &str) -> Vec<String> {
        let start = source.find(parser).expect("the parser in the copy");
        let body = &source[start..];
        let end = body.find("\n}\n").expect("the end of the parser");
        body[..end]
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|name| !name.is_empty() && !name.contains(' '))
            .map(str::to_string)
            .collect()
    }

    const KEY_SOURCE: &str = include_str!("../../crates/danywhere-core/src/key_combo/key.rs");
    const MODIFIER_SOURCE: &str =
        include_str!("../../crates/danywhere-core/src/key_combo/modifiers.rs");

    #[test]
    fn each_report_on_a_tap_through_hotkey_reaches_the_coordinator_as_itself() {
        assert_eq!(
            tap_through_phase(HotkeyState::Pressed),
            TapThroughPhase::Pressed
        );
        assert_eq!(tap_through_phase(HotkeyState::Held), TapThroughPhase::Held);
        assert_eq!(
            tap_through_phase(HotkeyState::Released),
            TapThroughPhase::Released
        );
        assert_eq!(
            tap_through_phase(HotkeyState::Tapped),
            TapThroughPhase::Tapped
        );
    }

    #[test]
    fn the_core_copy_parses_every_key_name_as_handy_keys_does() {
        let names = names_in(KEY_SOURCE, "impl FromStr for Key");
        assert!(names.len() > 100, "too few key names read: {}", names.len());
        for name in names {
            let theirs = handy_keys::Key::from_str(&name).map(|key| key.to_string());
            let ours = danywhere_core::key_combo::Key::from_str(&name).map(|key| key.to_string());
            assert_eq!(theirs.ok(), ours.ok(), "key name {name}");
        }
    }

    #[test]
    fn the_core_copy_parses_every_modifier_name_as_handy_keys_does() {
        let names = names_in(MODIFIER_SOURCE, "fn parse_single");
        assert!(
            names.len() > 40,
            "too few modifier names read: {}",
            names.len()
        );
        for name in names {
            let theirs = handy_keys::Hotkey::from_str(&format!("{name}+k"))
                .map(|hotkey| hotkey.modifiers.bits());
            let ours = danywhere_core::key_combo::Hotkey::from_str(&format!("{name}+k"))
                .map(|hotkey| hotkey.modifiers.bits());
            assert_eq!(theirs.ok(), ours.ok(), "modifier name {name}");
        }
    }

    #[test]
    fn the_core_copy_writes_combinations_as_handy_keys_does_here() {
        let macos = danywhere_core::append_text::KeyPlatform::current()
            == danywhere_core::append_text::KeyPlatform::Macos;
        for raw in [
            "ctrl+space",
            "option_left+shift+k",
            "command_right+ctrl_left+enter",
            "fn+f5",
            "super+alt+tab",
            "shift_right",
            "ctrl+option+command+shift",
        ] {
            let theirs: Hotkey = raw.parse().expect("handy-keys parses it");
            let ours = to_core(theirs).expect("the copy knows the key");
            assert_eq!(
                ours.to_handy_string_for(macos),
                theirs.to_handy_string(),
                "{raw}"
            );
        }
    }
}
