//! DanyWhere: the app's side of "Forward typed keys"
//! (`danywhere_core::typed_keys`): the core's [`Forwarding`] fed by the
//! coordinator's phases, the flow's end and the paste threads, its actions
//! sent to handy-keys' sluice through the manager thread, and a clock that
//! refreshes the sluice while a dictation runs and asks it how many keys
//! wait, which the overlay shows.
//!
//! Exists only while handy-keys is the keyboard implementation; nothing
//! here sees a key, only how many wait.
//!
//! Where the system reads the focused field (Linux, through AT-SPI:
//! `danywhere_platform::focused_field`), the sluice holds a fresh key press
//! only while its gate is open (`handy_keys::SluiceGate`), and the guard,
//! on a thread of its own, keeps it open (`typed_keys::OPEN_FOR`, from the
//! beginning of each look) while its looks find the field known not to
//! take a password (`typed_keys::change_for`): at the start of holding, at
//! each word that the focus may have moved and `typed_keys::LOOK_EVERY`
//! after each look. A word that the focus moved shuts the gate at once, and
//! a look begun before it opens nothing (`SluiceGate::ticket`); a password
//! field shuts it too: what is typed then goes on at once, and what was held
//! before waits for the text as always, so it doesn't go into a password
//! dialog that came to the front by itself while that is in front (one still
//! in front at the dictation's end gets it with the text, as any window
//! would). A look that doesn't know leaves
//! the gate to run out, and a key typed after that lets out what is held
//! first, so nothing typed overtakes what was typed before it. No look ever
//! holds up the coordinator: before the first answer the gate is shut.
//!
//! On Windows the guard looks at the field with the focus itself
//! (`danywhere_platform::focused_field::look_now`) while the sluice holds
//! and keeps the hook's gate open for the window in front only where that
//! field is known to take no password (`typed_keys::change_for`), by the
//! same rule: a password field shuts it, and a key typed there goes to the
//! application at once; in doubt it runs out, and what is held goes out
//! before the next key. ("Forward typed keys" doesn't act on Windows yet,
//! `typed_keys::ACTS_ON`: nothing holds there, and the looks sleep.)

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::append_text::KeyPlatform;
use danywhere_core::transcription_coordinator::RecordingPhase;
use danywhere_core::typed_keys::{
    self, Forwarding, GateChange, HeldEvents, KeeperAction, Look, TypedKeys,
};
use danywhere_platform::focused_field::WatchedField;
use log::{info, warn};
use tauri::{AppHandle, Manager};

use super::handy_keys::{self, SluiceOp};
use crate::app_ports::AppSide;

/// How long the paste thread waits at most for a receipt-sequenced paste to
/// settle, which sends the appended keys once the application read the
/// text: its own longest wait for a read, and a second for the main thread.
const SETTLE_WAIT: Duration =
    danywhere_platform::paste_tx::RESTORE_TIMEOUT.saturating_add(Duration::from_secs(1));

/// At the app's end: how long it waits for the held keys to have gone out.
const OUT_AT_EXIT: Duration = Duration::from_millis(500);

/// The app's [`TypedKeys`], kept in Tauri's state.
pub struct AppTypedKeys {
    app: AppHandle,
    forwarding: Mutex<Forwarding>,
    /// Wakes the clock when holding begins, so it asks at once.
    wake: Mutex<Sender<()>>,
    /// The focused field, where this system reads it (Linux).
    field: Option<Arc<dyn WatchedField>>,
    /// Wakes the guard (Linux) or the gate's looks (Windows): holding
    /// began, or the focus may have moved.
    guard: Mutex<Sender<()>>,
    /// The sluice's gate, once the guard asked for it while holding: shut
    /// at once at a word that the focus moved.
    gate: Arc<Mutex<Option<Arc<::handy_keys::SluiceGate>>>>,
    /// The start and hold shortcuts close the sluice in the tap, as last
    /// told to handy-keys (`None`: not yet).
    triggers: Mutex<Option<bool>>,
    /// The settings changed: the clock looks again whether they close it.
    triggers_due: std::sync::atomic::AtomicBool,
}

impl AppTypedKeys {
    /// Starts it with its clock, which ends with it.
    pub fn start(app: &AppHandle) -> Arc<Self> {
        let (wake, woken) = mpsc::channel();
        let (guard, guarded) = mpsc::channel();
        let field = danywhere_platform::focused_field::system();
        let gate: Arc<Mutex<Option<Arc<::handy_keys::SluiceGate>>>> = Arc::default();
        if let Some(field) = &field {
            let moved = Mutex::new(guard.clone());
            let shut = Arc::clone(&gate);
            field.on_change(Box::new(move || {
                if let Some(gate) = shut.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                    gate.shut();
                }
                let _ = moved
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .send(());
            }));
        }
        let keys = Arc::new(Self {
            app: app.clone(),
            forwarding: Mutex::new(Forwarding::default()),
            wake: Mutex::new(wake),
            field,
            guard: Mutex::new(guard),
            gate,
            triggers: Mutex::new(None),
            triggers_due: std::sync::atomic::AtomicBool::new(true),
        });
        if keys.field.is_some() {
            let watching = Arc::downgrade(&keys);
            let started = std::thread::Builder::new()
                .name("typed-keys-guard".into())
                .spawn(move || Self::guard(&watching, &guarded));
            if let Err(e) = started {
                warn!("Forward typed keys: its guard didn't start ({e}); nothing is held");
            }
        } else if KeyPlatform::current() == KeyPlatform::Windows {
            // Only Windows' hook reads the gate without a reading of the
            // focus that tells its moves: macOS keeps the tap away from a
            // secure field itself.
            let looking = Arc::downgrade(&keys);
            let started = std::thread::Builder::new()
                .name("typed-keys-gate".into())
                .spawn(move || Self::gate_looks(&looking, &guarded));
            if let Err(e) = started {
                // The gate stays shut: nothing is held.
                warn!("Forward typed keys: its looks at the focused field didn't start ({e}); nothing is held");
            }
        }
        keys.settle_triggers();
        let ticking = Arc::downgrade(&keys);
        let started = std::thread::Builder::new()
            .name("typed-keys".into())
            .spawn(move || Self::clock(&ticking, &woken));
        if let Err(e) = started {
            warn!("Forward typed keys: its clock didn't start ({e}); the sluice's own hold time stands");
        }
        keys
    }

    /// The coordinator reported `phase` (`EffectRunner::phase`).
    pub fn on_phase(&self, phase: RecordingPhase) {
        let surface = AppSide::of(&self.app);
        // Read before the lock, and only at a start: nothing else needs it.
        // The focused field isn't asked here: the guard asks it, and the
        // gate stays shut until it answered.
        let applies = phase == RecordingPhase::Started && {
            let settings = crate::settings_store::get_settings(&self.app);
            typed_keys::applies(&settings, KeyPlatform::current())
        };
        // The newest recording session is the one whose phase this is: a
        // start begins it before `Started` (`actions::begin_recording_session`).
        let session = crate::actions::current_recording_session(&self.app);
        self.act(|forwarding| {
            forwarding.on_phase(phase, session, || applies, Instant::now(), &surface)
        });
    }

    /// A start or hold key's press closed the sluice in handy-keys' tap
    /// (`typed_keys::Keeper::on_trigger_closed`); told on the manager's
    /// thread before the press goes to the coordinator.
    pub fn on_trigger_closed(&self) {
        self.act(|forwarding| forwarding.on_trigger_closed(Instant::now()));
        // The clock looks sooner while the press is unsettled.
        let _ = self
            .wake
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(());
    }

    /// A press closed the sluice in handy-keys' tap, but its shortcut was
    /// unregistered before the manager's thread read it, so no coordinator
    /// hears of it: what it held goes out at once.
    pub fn on_trigger_dropped(&self) {
        let now = Instant::now();
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| {
            let _ = forwarding.on_trigger_closed(now);
            forwarding.on_key_settled(now, false, &surface)
        });
    }

    /// The coordinator handled a key's edge received at `received_at`
    /// (`EffectRunner::key_edge_settled`).
    pub fn on_key_settled(&self, received_at: Instant, recording: bool) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_key_settled(received_at, recording, &surface));
    }

    /// The settings changed: whether the start and hold shortcuts close the
    /// sluice in the tap is looked at again on the clock's thread.
    pub fn settings_changed(&self) {
        self.triggers_due
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = self
            .wake
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(());
    }

    /// Tells handy-keys whether the start and hold shortcuts close the
    /// sluice in the tap: where "Forward typed keys" holds here and this
    /// system closes there (`typed_keys::closes_in_tap`), and only on a
    /// change.
    fn settle_triggers(&self) {
        if !self
            .triggers_due
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let platform = KeyPlatform::current();
        let on = typed_keys::closes_in_tap(platform) && {
            let settings = crate::settings_store::get_settings(&self.app);
            typed_keys::applies(&settings, platform)
        };
        let mut told = self.triggers.lock().unwrap_or_else(PoisonError::into_inner);
        if *told == Some(on) {
            return;
        }
        if handy_keys::sluice(
            &self.app,
            SluiceOp::Triggers {
                on,
                switch_keys: typed_keys::switch_keys(platform)
                    .iter()
                    .map(|key| key.to_string())
                    .collect(),
            },
        ) {
            *told = Some(on);
        }
    }

    /// The coordinator's phase changed (a flow step too): a sign that the
    /// dictation moves, for the clock's refreshing (`typed_keys::Keeper::on_sign`).
    pub fn on_sign(&self, recording: bool) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_sign(Instant::now(), recording, &surface));
    }

    /// A step of the work of the dictation of recording session `session`
    /// began that may take `limit` by its own limit (`Surface::work_step`,
    /// `typed_keys::Keeper::on_step`).
    pub fn on_step(&self, session: Option<u64>, limit: std::time::Duration) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_step(Instant::now(), session, limit, &surface));
    }

    /// The pipeline of the dictation of recording session `session`
    /// finished (`Session::finished`).
    pub fn on_finished(&self, session: u64) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_finished(session, Instant::now(), &surface));
    }

    /// The guard (Linux): while keys are held, looks at the focused field
    /// at each word that the focus may have moved and
    /// `typed_keys::LOOK_EVERY` after each look, and keeps the sluice's gate
    /// open while its looks find no password field
    /// (`typed_keys::change_for`); shuts it for a password field and once
    /// holding ends, and leaves it to run out where a look doesn't know.
    /// Ends with `keys`.
    fn guard(keys: &std::sync::Weak<Self>, woken: &Receiver<()>) {
        let mut was_open = false;
        loop {
            let holding = match keys.upgrade() {
                Some(keys) => keys.holding(),
                None => break,
            };
            if !holding {
                if let Some(keys) = keys.upgrade() {
                    if let Some(gate) = keys.kept_gate().take() {
                        gate.shut();
                    }
                }
                was_open = false;
            }
            // Idle: sleep until holding begins (or the focus moves).
            let wait = if holding {
                typed_keys::LOOK_EVERY
            } else {
                Duration::from_secs(3600)
            };
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken.recv_timeout(wait) {
                break;
            }
            while woken.try_recv().is_ok() {}
            let Some(keys) = keys.upgrade() else {
                break;
            };
            if !keys.holding() {
                continue;
            }
            // Asked without the lock, which the word that the focus moved
            // takes on the reader's thread.
            let known = keys.kept_gate().clone();
            let gate = match known {
                Some(gate) => Some(gate),
                None => {
                    let asked = keys
                        .ask_within(typed_keys::ANSWER_WAIT, SluiceOp::Gate)
                        .flatten();
                    keys.kept_gate().clone_from(&asked);
                    asked
                }
            };
            let (Some(gate), Some(field)) = (gate, &keys.field) else {
                continue;
            };
            let ticket = gate.ticket();
            let began = Instant::now();
            let field = field.look();
            let change = typed_keys::change_for(
                Look {
                    window: Some(::handy_keys::LINUX_WINDOW),
                    field,
                },
                began,
            );
            let open = match change {
                GateChange::Open { window, until } => gate.allow_since(ticket, window, until),
                GateChange::Shut => {
                    gate.shut();
                    false
                }
                GateChange::Leave => false,
            };
            if was_open != open {
                was_open = open;
                if was_open {
                    info!("Forward typed keys: holding, no password field has the focus");
                } else {
                    info!("Forward typed keys: not holding fresh keys, the focused field may take a password or isn't known");
                }
            }
        }
    }

    /// Windows: while the sluice holds, looks at the field with the focus
    /// every [`typed_keys::LOOK_EVERY`] and keeps the hook's gate open for
    /// the window in front only as long as the last look allows
    /// (`typed_keys::change_for`, from the look's beginning; a look begun
    /// before a click or a change of focus opens nothing,
    /// `SluiceGate::ticket`). A look that hangs, answers after
    /// `typed_keys::LOOK_WITHIN` or knows nothing leaves the gate to run
    /// out. Ends with `keys`.
    fn gate_looks(keys: &std::sync::Weak<Self>, woken: &Receiver<()>) {
        let mut gate: Option<Arc<::handy_keys::SluiceGate>> = None;
        loop {
            let holding = keys.upgrade().is_some_and(|keys| keys.holding());
            let wait = if holding {
                typed_keys::LOOK_EVERY
            } else {
                Duration::from_secs(3600)
            };
            if holding {
                let Some(keys) = keys.upgrade() else {
                    break;
                };
                if gate.is_none() {
                    gate = keys
                        .ask_within(typed_keys::ANSWER_WAIT, SluiceOp::Gate)
                        .flatten();
                }
                if let Some(gate) = &gate {
                    // A click, a change of focus or a shut since the look
                    // began keeps its answer from opening the gate.
                    let ticket = gate.ticket();
                    let began = Instant::now();
                    let look = danywhere_platform::focused_field::look_now();
                    match typed_keys::change_for(look, began) {
                        GateChange::Open { window, until }
                            if began.elapsed() <= typed_keys::LOOK_WITHIN =>
                        {
                            gate.allow_since(ticket, window, until);
                        }
                        GateChange::Shut => gate.secret_field(),
                        // Late or in doubt: the gate runs out.
                        GateChange::Open { .. } | GateChange::Leave => {}
                    }
                }
            } else if let Some(gate) = &gate {
                gate.shut();
            }
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken.recv_timeout(wait) {
                break;
            }
        }
        if let Some(gate) = gate {
            gate.shut();
        }
    }

    fn kept_gate(&self) -> std::sync::MutexGuard<'_, Option<Arc<::handy_keys::SluiceGate>>> {
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets everything held out now and holds no more for any dictation,
    /// whatever they do next.
    fn let_go(&self) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.let_go(&surface));
    }

    /// The app ends: what is held goes out before it does, as long as
    /// [`OUT_AT_EXIT`] allows (a process that ends frees the keyboard in
    /// any case; what it held would be lost).
    pub fn let_out_at_exit(&self) {
        // A press closed in the tap holds before any dictation does.
        if !self.keeps_keys() {
            return;
        }
        info!("Forward typed keys: the app ends, letting the held keys out");
        self.let_go();
        let until = Instant::now() + OUT_AT_EXIT;
        // Open, not only empty: while it still sends what it held, it holds
        // none, and a process that ended then would lose them.
        while Instant::now() < until {
            match self.ask_within(Duration::from_millis(100), SluiceOp::Open) {
                Some(Some(true)) | Some(None) | None => break,
                Some(Some(false)) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    /// The clock: sleeps as long as the core says, or until holding begins,
    /// and ends with `keys`.
    fn clock(keys: &std::sync::Weak<Self>, woken: &Receiver<()>) {
        let mut sleep = typed_keys::TICK;
        loop {
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken.recv_timeout(sleep) {
                break;
            }
            let Some(keys) = keys.upgrade() else {
                break;
            };
            keys.settle_triggers();
            let surface = AppSide::of(&keys.app);
            let action = Forwarding::poll(&keys.forwarding, &*keys, &surface, Instant::now());
            keys.run(action);
            sleep = keys.lock().next_tick();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Forwarding> {
        self.forwarding
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Keys typed during a dictation are held back now.
    pub(crate) fn holding(&self) -> bool {
        self.lock().holding()
    }

    /// Keys typed are held back now, by a dictation or by a start or hold
    /// key's press closed in the tap that nothing settled yet (also for
    /// `app_ports::package_replaced`, which waits for them).
    pub(crate) fn keeps_keys(&self) -> bool {
        self.lock().keeps_keys()
    }

    fn act(&self, step: impl FnOnce(&mut Forwarding) -> KeeperAction) {
        let action = step(&mut self.lock());
        self.run(action);
    }

    /// Runs `action` on the sluice.
    fn run(&self, action: KeeperAction) {
        let op = match action {
            KeeperAction::Nothing => return,
            KeeperAction::Close => {
                let _ = self
                    .wake
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .send(());
                let _ = self
                    .guard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .send(());
                info!("Forward typed keys: holding the keys typed during this dictation");
                SluiceOp::Close {
                    switch_keys: typed_keys::switch_keys(KeyPlatform::current())
                        .iter()
                        .map(|key| key.to_string())
                        .collect(),
                }
            }
            KeeperAction::Refresh => SluiceOp::Refresh,
            KeeperAction::ReleaseAll => {
                info!("Forward typed keys: letting the held keys out");
                SluiceOp::OpenAll
            }
        };
        handy_keys::sluice(&self.app, op);
    }

    fn ask_within<T>(&self, wait: Duration, op: impl FnOnce(Sender<T>) -> SluiceOp) -> Option<T> {
        let (tx, rx) = mpsc::channel();
        if !handy_keys::sluice(&self.app, op(tx)) {
            return None;
        }
        rx.recv_timeout(wait).ok()
    }
}

/// How many events the sluice holds, for the overlay's number.
impl HeldEvents for AppTypedKeys {
    fn held_events(&self) -> Option<usize> {
        self.ask_within(typed_keys::ANSWER_WAIT, SluiceOp::Held)
            .flatten()
    }
}

impl TypedKeys for AppTypedKeys {
    fn delivery_begins(&self, session: u64) {
        self.lock().on_delivery_begins(session);
    }

    /// Every other paste returned once its keys were posted, which the
    /// sluice's replay comes after; a receipt-sequenced paste still owes
    /// the appended keys until the application read the text.
    fn wait_until_in(&self) {
        if !self.holding() {
            return;
        }
        if !danywhere_platform::paste_tx::settled_within(SETTLE_WAIT) {
            warn!(
                "Forward typed keys: the paste hadn't settled after {SETTLE_WAIT:?}; letting the held keys out all the same"
            );
        }
    }

    fn delivery_ends(&self, session: u64) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_delivery_ends(session, Instant::now(), &surface));
    }
}

/// The app's [`TypedKeys`], where handy-keys runs.
pub fn of(app: &AppHandle) -> Option<Arc<AppTypedKeys>> {
    app.try_state::<Arc<AppTypedKeys>>()
        .map(|keys| Arc::clone(keys.inner()))
}
