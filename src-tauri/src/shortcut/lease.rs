//! DanyWhere: the app's side of the keys a recording takes from typing only on
//! loan (`danywhere_core::key_lease`): the way to everybody a press goes
//! through, and a backend that hears of each registration.
//!
//! Only handy-keys' registrations are looked after. They are given back here
//! on the caller's thread, past handy-keys' own, the shortcuts', the
//! coordinator's and the main thread (`handy_keys::let_go_now`). The system's
//! shortcuts are registered and given back on the main thread alone, on every
//! system (`tauri-plugin-global-shortcut`), so none takes any other key.

use std::time::Instant;

use tauri::{AppHandle, Manager};

use super::backend::{ShortcutBackend, Unregistered};
use super::handy_keys::{self, NO_ANSWER};
use super::work::ShortcutWork;
use danywhere_core::key_lease::{Answer, KeyLease, Part, Way};
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_core::workflow::decide::Said;
use danywhere_core::workflow::registration::by_state::How;

/// The app's [`Way`].
struct AppWay(AppHandle);

impl Way for AppWay {
    fn ask(&self, part: Part, answer: Answer) {
        match part {
            Part::Flow => match self.0.try_state::<TranscriptionCoordinator>() {
                Some(coordinator) => coordinator.ask(answer),
                None => answer(),
            },
            Part::Registration => match self.0.try_state::<ShortcutWork>() {
                Some(work) => work.send("say that it goes on", answer),
                None => answer(),
            },
            Part::Keyboard => handy_keys::ask(&self.0, answer),
        }
    }

    fn let_go(&self, keys: &[ShortcutBinding]) -> bool {
        handy_keys::let_go_now(&self.0, keys)
    }

    fn back(&self, keys: Vec<ShortcutBinding>) {
        super::profile_sync::taken_anew(&self.0, keys);
    }
}

/// The app's one, for Tauri's state.
pub(crate) fn for_app(app: &AppHandle) -> KeyLease {
    KeyLease::new(AppWay(app.clone()))
}

/// Whether the binding `id` is given back to the app in front.
pub(crate) fn is_off(app: &AppHandle, id: &str) -> bool {
    let lease = app.try_state::<KeyLease>();
    lease.is_some_and(|lease| lease.is_off(id))
}

/// `backend`, whose registrations the app's lease hears of where it is
/// handy-keys.
pub(crate) fn wrap(app: &AppHandle, backend: Box<dyn ShortcutBackend>) -> Box<dyn ShortcutBackend> {
    match app.try_state::<KeyLease>() {
        Some(lease) if backend.implementation() == KeyboardImplementation::HandyKeys => {
            Box::new(Leased {
                backend,
                lease: lease.inner().clone(),
            })
        }
        _ => backend,
    }
}

/// A backend whose registrations `lease` hears of.
pub(crate) struct Leased {
    pub backend: Box<dyn ShortcutBackend>,
    pub lease: KeyLease,
}

/// What `error` of `binding` may say (`Said`), still telling a registration
/// given up on from a refused one.
fn said(binding: &ShortcutBinding, error: String) -> String {
    let said = Said::of(&binding.id, &error).to_string();
    match handy_keys::gave_up(&error) && said != error {
        true => format!("{NO_ANSWER}{said}"),
        false => said,
    }
}

impl ShortcutBackend for Leased {
    fn implementation(&self) -> KeyboardImplementation {
        self.backend.implementation()
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.register_as(binding, How::ByName)
    }

    fn register_as(&self, binding: &ShortcutBinding, how: How) -> Result<(), String> {
        if !self.lease.takes(binding, Instant::now()) {
            return Err("the keys are given back to the app in front for now".to_string());
        }
        let done = self.backend.register_as(binding, how);
        if done.is_err() {
            self.lease.gives_up(&binding.id, Instant::now());
        }
        done.map_err(|error| said(binding, error))
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        self.unregister_noting(binding).map(|_| ())
    }

    fn unregister_noting(&self, binding: &ShortcutBinding) -> Result<Unregistered, String> {
        if self.lease.is_off(&binding.id) {
            return Ok(Unregistered::Off);
        }
        let done = self.backend.unregister_noting(binding);
        self.lease.gives_up(&binding.id, Instant::now());
        done.map_err(|error| said(binding, error))
    }

    fn let_go(&self, last: &ShortcutBinding) {
        self.backend.let_go(last);
    }

    fn validate(&self, raw: &str) -> Result<(), String> {
        self.backend.validate(raw)
    }
}

#[cfg(test)]
mod tests;
