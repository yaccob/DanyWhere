//! DanyWhere: the app's side of "Forward typed keys"
//! (`danywhere_core::typed_keys`): the core's [`Keeper`] fed by the
//! coordinator's phases, the flow's end and the paste threads, its actions
//! sent to handy-keys' sluice through the manager thread, and a clock that
//! refreshes the sluice while a dictation runs.
//!
//! Exists only while handy-keys is the keyboard implementation; nothing
//! here sees a key, only how many wait.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::append_text::KeyPlatform;
use danywhere_core::transcription_coordinator::RecordingPhase;
use danywhere_core::typed_keys::{self, Keeper, KeeperAction, TypedKeys};
use log::{info, warn};
use tauri::{AppHandle, Manager};

use super::handy_keys::{self, SluiceOp};

/// How long the paste thread waits for the keys typed before the end key to
/// come back through the tap after they were let out.
const DRAIN_WAIT: Duration = Duration::from_millis(500);

/// After those keys went out: the application in front reads the clipboard
/// for the text's paste before it holds the end key's part.
const PICKUP_BEFORE_APPEND: Duration = Duration::from_millis(150);

/// The app's [`TypedKeys`], kept in Tauri's state.
pub struct AppTypedKeys {
    app: AppHandle,
    keeper: Mutex<Keeper>,
}

impl AppTypedKeys {
    /// Starts it with its clock, which ends with it.
    pub fn start(app: &AppHandle) -> Arc<Self> {
        let keys = Arc::new(Self {
            app: app.clone(),
            keeper: Mutex::new(Keeper::default()),
        });
        let ticking = Arc::downgrade(&keys);
        let started = std::thread::Builder::new()
            .name("typed-keys".into())
            .spawn(move || loop {
                std::thread::sleep(typed_keys::TICK);
                let Some(keys) = ticking.upgrade() else {
                    break;
                };
                keys.act(|keeper| keeper.tick(Instant::now()));
            });
        if let Err(e) = started {
            warn!("Forward typed keys: its clock didn't start ({e}); the sluice's own hold time stands");
        }
        keys
    }

    /// The coordinator reported `phase` (`EffectRunner::phase`).
    pub fn on_phase(&self, phase: RecordingPhase) {
        match phase {
            RecordingPhase::Started => {
                let settings = crate::settings_store::get_settings(&self.app);
                if typed_keys::applies(&settings, KeyPlatform::current()) {
                    self.act(|keeper| keeper.on_started(Instant::now()));
                }
            }
            RecordingPhase::Stopped => self.act(Keeper::on_stopped),
            RecordingPhase::Cancelled => self.act(Keeper::on_cancelled),
            RecordingPhase::Locked => {}
        }
    }

    /// The dictation's pipeline finished (`Session::finished`).
    pub fn on_finished(&self) {
        self.act(Keeper::on_finished);
    }

    fn holding(&self) -> bool {
        self.keeper
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .holding()
    }

    fn act(&self, step: impl FnOnce(&mut Keeper) -> KeeperAction) {
        let action = step(&mut self.keeper.lock().unwrap_or_else(PoisonError::into_inner));
        let op = match action {
            KeeperAction::Nothing => return,
            KeeperAction::Close => {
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
        let (tx, rx) = mpsc::channel();
        if !handy_keys::sluice(&self.app, op(tx)) {
            return None;
        }
        rx.recv_timeout(Duration::from_millis(500)).ok()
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
        self.act(|keeper| {
            keeper.on_delivery_begins();
            KeeperAction::Nothing
        });
    }

    fn delivery_ends(&self) {
        self.act(Keeper::on_delivery_ends);
    }
}

/// The app's [`TypedKeys`], where handy-keys runs.
pub fn of(app: &AppHandle) -> Option<Arc<AppTypedKeys>> {
    app.try_state::<Arc<AppTypedKeys>>()
        .map(|keys| Arc::clone(keys.inner()))
}
