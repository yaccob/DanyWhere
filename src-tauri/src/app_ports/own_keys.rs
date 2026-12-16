//! DanyWhere: the app's side of DanyWhere's own keys after a dictation's
//! text (`danywhere_core::own_keys`): how they reach the application now,
//! the shortcuts stepping aside for them, and the notice for a key that
//! wasn't sent or that a shortcut took.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::append_text::{AppendKey, KeyPlatform};
use danywhere_core::notices::{self, Notice, NoticeCode, NoticeSource};
use danywhere_core::own_keys::{Reach, StepAside, Unsent};

use super::AppSide;

/// How the keys DanyWhere sends reach the application now: by the stored
/// backend, and taken while Carbon hot keys may hold the shortcuts (Secure
/// Input on, or the fallback's hot keys not let go of yet).
pub fn reach(app: &AppHandle) -> Reach {
    let carbon = danywhere_platform::secure_input::is_enabled_now()
        || app
            .try_state::<danywhere_platform::secure_input::SecureInput>()
            .is_some_and(|monitor| danywhere_platform::secure_input::holds_hot_keys(&monitor));
    Reach::of(
        crate::settings_store::get_settings(app).keyboard_implementation,
        KeyPlatform::current(),
    )
    .with_carbon_hot_keys(carbon)
}

/// The shortcuts registered now, stepping aside for a key of DanyWhere's:
/// the profile's shortcuts (`profile_sync`), Escape while it is registered,
/// and the Carbon hot keys of the Secure Input fallback.
pub struct ShortcutsAside {
    app: AppHandle,
}

impl ShortcutsAside {
    pub fn new(app: &AppHandle) -> Self {
        Self { app: app.clone() }
    }
}

impl StepAside for ShortcutsAside {
    fn take_off(&mut self, key: AppendKey) -> Result<(), String> {
        crate::shortcut::profile_sync::take_off(&self.app, key)?;
        crate::shortcut::take_off_cancel(&self.app, key)?;
        match self
            .app
            .try_state::<danywhere_platform::secure_input::SecureInput>()
        {
            Some(monitor) => {
                danywhere_platform::secure_input::take_off_hot_keys(&monitor, &|combination| {
                    danywhere_core::own_keys::heard_by(combination, key)
                })
            }
            None => Ok(()),
        }
    }

    fn put_back(&mut self) {
        crate::shortcut::profile_sync::put_back(&self.app);
        crate::shortcut::put_back_cancel(&self.app);
        if self
            .app
            .try_state::<danywhere_platform::secure_input::SecureInput>()
            .is_some()
        {
            super::secure_input::reconcile_fallback(&self.app);
        }
    }
}

/// What came of DanyWhere's keys after a text: a key that wasn't sent is
/// told (`KeyNotSent`), and keys that went out end that notice.
pub fn sent(app: &AppHandle, sent: &Result<(), Unsent>) {
    match sent {
        Ok(()) => notices::clear(&AppSide::of(app), NoticeSource::Keys),
        Err(unsent) => {
            log::warn!("{unsent}");
            tell_not_sent(app);
        }
    }
}

/// DanyWhere's `key` came back as a shortcut's press after all, which took
/// it from the application.
pub fn taken(app: &AppHandle, key: AppendKey, binding_id: &str) {
    log::warn!("{key:?}, which DanyWhere sent, was taken by the shortcut '{binding_id}'");
    tell_not_sent(app);
}

/// Raises `KeyNotSent`; on the overlay only while no recording has it.
fn tell_not_sent(app: &AppHandle) {
    let side = AppSide::of(app);
    let notice = Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys);
    let recording = app
        .try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|recorder| recorder.is_recording());
    if recording {
        notices::raise_without_overlay(&side, notice);
    } else {
        notices::raise(&side, notice);
    }
}
