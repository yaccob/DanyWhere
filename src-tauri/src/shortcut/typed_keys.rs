//! DanyWhere: the app's side of "Forward typed keys"
//! (`danywhere_core::typed_keys`): the core's [`Forwarding`] fed by the
//! coordinator's phases, the flow's end and the paste threads, its actions
//! sent to handy-keys' sluice through the manager thread, and a clock that
//! refreshes the sluice while a dictation runs and asks it how many keys
//! wait, which the overlay shows.
//!
//! Exists only while handy-keys is the keyboard implementation; nothing
//! here sees a key, only how many wait.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::append_text::KeyPlatform;
use danywhere_core::transcription_coordinator::RecordingPhase;
use danywhere_core::typed_keys::{self, Forwarding, HeldEvents, KeeperAction, TypedKeys};
use log::{info, warn};
use tauri::{AppHandle, Manager};

use super::handy_keys::{self, SluiceOp};
use crate::app_ports::AppSide;

/// How long the paste thread waits for the keys typed before the end key to
/// come back through the tap after they were let out.
const DRAIN_WAIT: Duration = Duration::from_millis(500);

/// After those keys went out: the application in front reads the clipboard
/// for the text's paste before it holds the end key's part.
const PICKUP_BEFORE_APPEND: Duration = Duration::from_millis(150);

/// The app's [`TypedKeys`], kept in Tauri's state.
pub struct AppTypedKeys {
    app: AppHandle,
    forwarding: Mutex<Forwarding>,
    /// Wakes the clock when holding begins, so it asks at once.
    wake: Mutex<Sender<()>>,
}

impl AppTypedKeys {
    /// Starts it with its clock, which ends with it.
    pub fn start(app: &AppHandle) -> Arc<Self> {
        let (wake, woken) = mpsc::channel();
        let keys = Arc::new(Self {
            app: app.clone(),
            forwarding: Mutex::new(Forwarding::default()),
            wake: Mutex::new(wake),
        });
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
        let applies = phase == RecordingPhase::Started && {
            let settings = crate::settings_store::get_settings(&self.app);
            typed_keys::applies(&settings, KeyPlatform::current())
        };
        self.act(|forwarding| forwarding.on_phase(phase, || applies, Instant::now(), &surface));
    }

    /// The dictation's pipeline finished (`Session::finished`).
    pub fn on_finished(&self) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_finished(&surface));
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

    fn holding(&self) -> bool {
        self.lock().holding()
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
                info!("Forward typed keys: holding the keys typed during this dictation");
                SluiceOp::Close {
                    switch_keys: typed_keys::switch_keys(KeyPlatform::current())
                        .iter()
                        .map(|key| key.to_string())
                        .collect(),
                }
            }
            KeeperAction::Mark => SluiceOp::Mark,
            KeeperAction::Refresh => SluiceOp::Refresh,
            KeeperAction::ReleaseAll => {
                info!("Forward typed keys: letting the held keys out");
                SluiceOp::OpenAll
            }
        };
        handy_keys::sluice(&self.app, op);
    }

    /// Asks the manager thread and waits a little for its answer.
    fn ask<T>(&self, op: impl FnOnce(Sender<T>) -> SluiceOp) -> Option<T> {
        self.ask_within(Duration::from_millis(500), op)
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
    fn held_before_end(&self) -> usize {
        if !self.holding() {
            return 0;
        }
        self.ask(SluiceOp::HeldBeforeMark).unwrap_or(0)
    }

    fn release_before_end(&self) {
        if self.ask(SluiceOp::OpenToMark).is_none() {
            return;
        }
        let until = Instant::now() + DRAIN_WAIT;
        while Instant::now() < until && self.ask(SluiceOp::Draining).unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(PICKUP_BEFORE_APPEND);
    }

    fn delivery_begins(&self) {
        self.lock().on_delivery_begins();
    }

    fn delivery_ends(&self) {
        let surface = AppSide::of(&self.app);
        self.act(|forwarding| forwarding.on_delivery_ends(&surface));
    }
}

/// The app's [`TypedKeys`], where handy-keys runs.
pub fn of(app: &AppHandle) -> Option<Arc<AppTypedKeys>> {
    app.try_state::<Arc<AppTypedKeys>>()
        .map(|keys| Arc::clone(keys.inner()))
}
