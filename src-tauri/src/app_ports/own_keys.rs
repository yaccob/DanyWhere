//! DanyWhere: the app's side of DanyWhere's own keys after a dictation's
//! text (`danywhere_core::own_keys`): how they reach the application now,
//! the shortcuts stepping aside for them, and the notice for a key that
//! wasn't sent or that a shortcut took, which a recording that has the
//! overlay leaves for the overlay's next free moment.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::append_text::{AppendKey, KeyPlatform};
use danywhere_core::notices::{self, Notice, NoticeCode, NoticeSource};
use danywhere_core::own_keys::{OwnKeys, Reach, StepAside, Tell, Unsent};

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
    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        let profile = crate::shortcut::profile_sync::take_off(&self.app, key)?;
        let cancel = crate::shortcut::take_off_cancel(&self.app, key)?;
        let carbon = match self
            .app
            .try_state::<danywhere_platform::secure_input::SecureInput>()
        {
            Some(monitor) => {
                danywhere_platform::secure_input::take_off_hot_keys(&monitor, &|combination| {
                    danywhere_core::own_keys::heard_by(combination, key)
                })?
            }
            None => false,
        };
        Ok(profile || cancel || carbon)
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

/// Whether a shortcut registered now would hear DanyWhere's `key`: the
/// profile's shortcuts, Escape and the Carbon hot keys of the Secure Input
/// fallback, each asked without waiting for a lock (the main thread asks,
/// `PlatformHost::shortcuts_on_key`). One that lies on it decides; else
/// one that can't be told now leaves it untold.
pub fn shortcuts_on_key(app: &AppHandle, key: AppendKey) -> Option<bool> {
    let carbon = match app.try_state::<danywhere_platform::secure_input::SecureInput>() {
        Some(monitor) => {
            danywhere_platform::secure_input::hot_keys_lie_on(&monitor, &|combination| {
                danywhere_core::own_keys::heard_by(combination, key)
            })
        }
        None => Some(false),
    };
    any_lies_on([
        crate::shortcut::profile_sync::lies_on(key),
        crate::shortcut::cancel_lies_on(app, key),
        carbon,
    ])
}

/// Of the answers of each kind of shortcut: one on the key decides, else
/// one that can't be told.
fn any_lies_on(answers: [Option<bool>; 3]) -> Option<bool> {
    if answers.contains(&Some(true)) {
        Some(true)
    } else if answers.contains(&None) {
        None
    } else {
        Some(false)
    }
}

/// What came of DanyWhere's keys after a text: a key that wasn't sent is
/// told (`KeyNotSent`), and keys that went out end that notice, unless it
/// still waits for the overlay and the person hasn't seen it
/// (`OwnKeys::went_out`).
pub fn sent(app: &AppHandle, sent: &Result<(), Unsent>) {
    match sent {
        Ok(()) => match own_keys(app) {
            Some(own) => own.keys_went_out(&AppSide::of(app)),
            None => notices::clear(&AppSide::of(app), NoticeSource::Keys),
        },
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

/// The overlay was hidden: a `KeyNotSent` that a recording kept from it
/// shows there now, while no recording runs and the person hasn't
/// dismissed it.
pub fn overlay_hidden(app: &AppHandle) {
    let Some(own) = own_keys(app) else {
        return;
    };
    if !own.overlay_free(recording(app)) {
        return;
    }
    let side = AppSide::of(app);
    let still = notices::active(danywhere_core::notices::NoticeStoreHost::notice_store(
        &side,
    ))
    .into_iter()
    .find(|notice| notice.source == NoticeSource::Keys);
    if let Some(notice) = still {
        crate::overlay::show_overlay_notice(app, &notice);
    }
}

/// Raises `KeyNotSent`: on the overlay unless a recording or a dictation's
/// session has it, and then on the overlay once it is free
/// ([`overlay_hidden`]).
fn tell_not_sent(app: &AppHandle) {
    let side = AppSide::of(app);
    let notice = Notice::new(NoticeCode::KeyNotSent, NoticeSource::Keys);
    let taken = recording(app) || crate::overlay::is_session_showing();
    let tell = match own_keys(app) {
        Some(own) => own.not_sent(taken),
        None => Tell::WithoutOverlay,
    };
    match tell {
        Tell::OnOverlay => notices::raise(&side, notice),
        Tell::WithoutOverlay => notices::raise_without_overlay(&side, notice),
    }
}

fn recording(app: &AppHandle) -> bool {
    app.try_state::<Arc<AudioRecordingManager>>()
        .is_some_and(|recorder| recorder.is_recording())
}

fn own_keys(app: &AppHandle) -> Option<OwnKeys> {
    app.try_state::<danywhere_core::dictation_state::DictationState>()
        .map(|state| state.own_keys().clone())
}

#[cfg(test)]
mod tests {
    use super::any_lies_on;

    #[test]
    fn a_shortcut_on_the_key_decides_and_one_untold_leaves_it_untold() {
        let table = [
            ([Some(false), Some(false), Some(false)], Some(false)),
            ([Some(true), Some(false), Some(false)], Some(true)),
            ([Some(false), Some(false), Some(true)], Some(true)),
            ([None, Some(true), Some(false)], Some(true)),
            ([Some(false), None, Some(false)], None),
            ([None, None, None], None),
        ];
        for (answers, lies) in table {
            assert_eq!(any_lies_on(answers), lies, "{answers:?}");
        }
    }

    /// Keys that went out end the notice of keys not sent only through
    /// `OwnKeys::keys_went_out`, which leaves one still owed to the overlay
    /// (tested in the core); only without the dictation state, where
    /// nothing can be owed, is it cleared as it is.
    #[test]
    fn keys_that_went_out_leave_a_notice_still_owed_to_the_core() {
        let source = include_str!("own_keys.rs");
        let start = source
            .find("pub fn sent(app: &AppHandle, sent: &Result<(), Unsent>) {")
            .expect("sent");
        let body = &source[start..];
        let body = &body[..body.find("\n}\n").expect("its end")];
        let went_out = &body[..body.find("Err(unsent)").expect("the other arm")];
        assert!(
            went_out.contains("Some(own) => own.keys_went_out(&AppSide::of(app)),"),
            "{went_out}"
        );
        assert_eq!(
            went_out.matches("notices::clear(").count(),
            1,
            "a clear of its own only where there is no dictation state: {went_out}"
        );
        assert!(
            went_out.contains("None => notices::clear(&AppSide::of(app), NoticeSource::Keys),"),
            "{went_out}"
        );
    }
}
