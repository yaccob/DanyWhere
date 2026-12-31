//! DanyWhere: the app's side of DanyWhere's own keys after a dictation's
//! text (`danywhere_core::own_keys`): how they reach the application now,
//! the shortcuts stepping aside for them, and the notice for a key that
//! wasn't sent or that a shortcut took, which a recording that has the
//! overlay leaves for the overlay's next free moment.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::append_text::{AppendKey, KeyPlatform};
use danywhere_core::dictation_state::DictationState;
use danywhere_core::end_run::key_of;
use danywhere_core::main_key::MainKeyReleases;
use danywhere_core::notices::{self, Notice, NoticeCode, NoticeSource, NoticeStoreHost};
use danywhere_core::own_keys::{
    held_down, After, Going, KeyWay, OwnKeys, Reach, StepAside, Tell, Unsent, Why,
};

use super::AppSide;

/// How the keys DanyWhere sends by the first of `ways` that takes them
/// reach the application now: by the stored backend and those ways
/// (`Reach::of_ways`), and taken while Carbon hot keys may hold the
/// shortcuts (Secure Input on, or the fallback's hot keys not let go of
/// yet).
pub fn reach(app: &AppHandle, ways: &[KeyWay]) -> Reach {
    let carbon = danywhere_platform::secure_input::is_enabled_now()
        || app
            .try_state::<danywhere_platform::secure_input::SecureInput>()
            .is_some_and(|monitor| danywhere_platform::secure_input::holds_hot_keys(&monitor));
    Reach::of_ways(
        crate::settings_store::get_settings(app).keyboard_implementation,
        KeyPlatform::current(),
        ways,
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
    /// Whatever registers through Tauri's plugin: the profile's shortcuts and
    /// Escape with Tauri's keyboard library, and the Carbon hot keys.
    fn held(&mut self, going: Going) -> bool {
        let releases = self.app.try_state::<MainKeyReleases>();
        releases.is_some_and(|releases| {
            let here = super::key_labels::keys_here(&self.app);
            let modifier_held = danywhere_platform::own_keys_out::modifiers_held;
            held_down(&releases, going, &here, modifier_held)
        })
    }

    fn take_off(&mut self, key: AppendKey) -> Result<bool, String> {
        let profile = crate::shortcut::profile_sync::take_off(&self.app, key)?;
        let cancel = crate::shortcut::take_off_cancel(&self.app, key)?;
        let carbon = match self
            .app
            .try_state::<danywhere_platform::secure_input::SecureInput>()
        {
            Some(monitor) => {
                let here = super::key_labels::keys_here(&self.app);
                danywhere_platform::secure_input::take_off_hot_keys(&monitor, &|combination| {
                    danywhere_core::own_keys::heard_by(combination, key, &here)
                })?
            }
            None => false,
        };
        Ok(profile || cancel || carbon)
    }

    /// Only the profile's shortcuts: Escape is no modifier, and the Carbon
    /// hot keys of macOS never hear DanyWhere's modifiers alone (only
    /// handy-keys on Linux does, `Reach::modifiers_heard`).
    fn take_off_modifiers(
        &mut self,
        own: Option<&OwnKeys>,
        modifiers: danywhere_core::key_combo::Modifiers,
    ) -> Result<bool, String> {
        crate::shortcut::profile_sync::take_off_modifiers(&self.app, own, modifiers)
    }

    fn put_back(&mut self) {
        let app = self.app.clone();
        crate::shortcut::profile_sync::put_back(&self.app, move || {
            crate::shortcut::put_back_cancel(&app);
            if app
                .try_state::<danywhere_platform::secure_input::SecureInput>()
                .is_some()
            {
                super::secure_input::reconcile_fallback(&app);
            }
        });
    }
}

/// Whether a shortcut registered now would hear DanyWhere's `key`: the
/// profile's shortcuts, Escape and the Carbon hot keys of the Secure Input
/// fallback, each asked without waiting for a lock (the main thread asks,
/// `PlatformHost::shortcuts_on_key`). One that lies on it decides; else
/// one that can't be told now leaves it untold.
pub fn shortcuts_on_key(app: &AppHandle, key: AppendKey) -> Option<bool> {
    let here = super::key_labels::keys_here(app);
    let carbon = match app.try_state::<danywhere_platform::secure_input::SecureInput>() {
        Some(monitor) => {
            danywhere_platform::secure_input::hot_keys_lie_on(&monitor, &|combination| {
                danywhere_core::own_keys::heard_by(combination, key, &here)
            })
        }
        None => Some(false),
    };
    any_lies_on([
        crate::shortcut::profile_sync::lies_on(key, &here),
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
/// told (`KeyNotSent`, `KeyNotSentWithoutText` where no text went in before it,
/// or `PasteFailed` where the paste keys before it couldn't be sent), and keys
/// that went out end that notice, unless it still waits for the overlay and the
/// person hasn't seen it (`OwnKeys::went_out`).
pub fn sent(app: &AppHandle, sent: &Result<(), Unsent>) {
    if let Some(notice) = after_keys(&AppSide::of(app), own_keys(app).as_ref(), sent) {
        tell_not_sent(app, notice);
    }
}

/// [`sent`] on the notices of `side`, with the app's ledger `own`: the
/// notice to raise, where keys weren't sent.
fn after_keys<A: NoticeStoreHost>(
    side: &A,
    own: Option<&OwnKeys>,
    sent: &Result<(), Unsent>,
) -> Option<Notice> {
    match sent {
        Ok(()) => {
            match own {
                Some(own) => own.keys_went_out(side),
                None => notices::clear(side, NoticeSource::Keys),
            }
            None
        }
        Err(unsent) if unsent.why == Why::Cancelled => {
            log::info!("{unsent}");
            None
        }
        Err(unsent) => {
            log::warn!("{unsent}");
            Some(notice_for(&unsent.why, own))
        }
    }
}

/// The notice for keys not sent for `why`: the paste failed where its own
/// keys couldn't be sent, since the text isn't in, sorted by where that
/// came from as the dictation's own paste is; else the key alone isn't, after a
/// text that is or with none.
fn notice_for(why: &Why, own: Option<&OwnKeys>) -> Notice {
    match why {
        Why::PasteFailed(origin) => {
            Notice::new(NoticeCode::PasteFailed, NoticeSource::Keys).with_origin(*origin)
        }
        _ => not_there(own),
    }
}

/// The notice that a key of DanyWhere's isn't in the application, by what `own`
/// says went in before it.
fn not_there(own: Option<&OwnKeys>) -> Notice {
    let code = own.map_or(NoticeCode::KeyNotSent, OwnKeys::code_not_sent);
    Notice::new(code, NoticeSource::Keys)
}

/// Presses `keys`, a workflow's, in the app in front, which has to be the same
/// still; on a thread of its own, behind a text that is just going in.
pub fn press_now(app: &AppHandle, keys: &[String]) {
    let keys: Vec<AppendKey> = keys.iter().filter_map(|key| key_of(key)).collect();
    let (host, app) = (super::platform::host(app), app.clone());
    let window = danywhere_platform::own_keys_out::front_window();
    std::thread::spawn(move || {
        let press = || {
            danywhere_platform::clipboard::press_keys(&host, keys, window, After::Nothing, &|_| {})
        };
        let pressed = match app.try_state::<DictationState>() {
            Some(state) => state.delivery_turn().take(press),
            None => press(),
        };
        if let Err(error) = pressed {
            log::warn!("A key of the workflow wasn't pressed: {error}");
        }
    });
}

/// A key of DanyWhere's came back as a shortcut's press after all, which took
/// it from the application.
pub fn taken(app: &AppHandle, binding_id: &str) {
    log::warn!("A key DanyWhere sent was taken by the shortcut '{binding_id}'");
    tell_not_sent(app, not_there(own_keys(app).as_ref()));
}

/// The overlay was hidden: a notice of the keys' (source `Keys`) that a
/// recording kept from it shows there now, while no recording runs and the
/// person hasn't dismissed it.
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

/// Raises `notice` (as [`sent`] tells it) as the keys' notice: on
/// the overlay unless a recording or a dictation's session has it, and
/// then on the overlay once it is free ([`overlay_hidden`]).
fn tell_not_sent(app: &AppHandle, notice: Notice) {
    let side = AppSide::of(app);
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
    use super::{after_keys, any_lies_on, notice_for};
    use danywhere_core::append_text::AppendKey;
    use danywhere_core::fake_app::FakeApp;
    use danywhere_core::notices::{self, Notice, NoticeCode, NoticeSource};
    use danywhere_core::own_keys::{After, OwnKeys, Unsent, Why};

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

    fn not_sent() -> Result<(), Unsent> {
        Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::ModifiersHeld,
        })
    }

    fn keys_notice(app: &FakeApp) -> Option<NoticeCode> {
        notices::active(&app.notices)
            .into_iter()
            .find(|notice| notice.source == NoticeSource::Keys)
            .map(|notice| notice.code)
    }

    /// Raises what [`after_keys`] asks for, as `tell_not_sent` does with
    /// a recording on the overlay (`own`'s notice owed to it).
    fn tell(app: &FakeApp, own: &OwnKeys, sent: &Result<(), Unsent>, recording: bool) {
        if let Some(notice) = after_keys(app, Some(own), sent) {
            own.not_sent(recording);
            notices::raise_without_overlay(app, notice);
        }
    }

    #[test]
    fn keys_that_went_out_dont_end_a_notice_the_person_never_saw() {
        // A key wasn't sent while the next recording had the overlay; the
        // next dictation's keys went out before the overlay was free.
        let app = FakeApp::default();
        let own = OwnKeys::new();
        tell(&app, &own, &not_sent(), true);
        assert_eq!(keys_notice(&app), Some(NoticeCode::KeyNotSent));
        assert_eq!(after_keys(&app, Some(&own), &Ok(())), None);
        assert_eq!(
            keys_notice(&app),
            Some(NoticeCode::KeyNotSent),
            "still owed to the overlay"
        );
        // Shown once the overlay was free: keys that go out end it.
        assert!(own.overlay_free(false));
        after_keys(&app, Some(&own), &Ok(()));
        assert_eq!(keys_notice(&app), None);
    }

    #[test]
    fn keys_that_went_out_end_a_notice_shown_and_without_a_ledger_any() {
        let app = FakeApp::default();
        let own = OwnKeys::new();
        tell(&app, &own, &not_sent(), false);
        after_keys(&app, Some(&own), &Ok(()));
        assert_eq!(keys_notice(&app), None);

        tell(&app, &own, &not_sent(), true);
        after_keys(&app, None, &Ok(()));
        assert_eq!(keys_notice(&app), None, "nothing can be owed");
    }

    #[test]
    fn a_paste_whose_own_keys_failed_is_told_as_a_failed_paste() {
        // Not "Text Inserted, Key Not Sent": the text isn't in.
        let app = FakeApp::default();
        let failed = Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::PasteFailed(None),
        });
        assert_eq!(
            after_keys(&app, Some(&OwnKeys::new()), &failed).map(|notice| notice.code),
            Some(NoticeCode::PasteFailed)
        );
        for why in [
            Why::ModifiersHeld,
            Why::ShortcutsStay("busy".into()),
            Why::WindowChanged,
            Why::WindowUnknown,
            Why::Failed("refused".into()),
        ] {
            for (after, code) in [
                (After::Text, NoticeCode::KeyNotSent),
                (After::Nothing, NoticeCode::KeyNotSentWithoutText),
            ] {
                let own = OwnKeys::new();
                own.go_after(after);
                assert_eq!(notice_for(&why, Some(&own)).code, code, "{why:?}");
            }
        }
    }

    /// Whoever cancelled a dictation knows why its keys didn't go out.
    #[test]
    fn keys_of_a_cancelled_dictation_are_told_to_nobody() {
        let cancelled = Err(Unsent {
            keys: vec![AppendKey::Enter],
            why: Why::Cancelled,
        });
        let own = OwnKeys::new();
        assert_eq!(
            after_keys(&FakeApp::default(), Some(&own), &cancelled),
            None
        );
    }

    // The same failure of the paste keys gets the same answer on the way
    // of the receipt-sequenced paste as on the dictation's own: the
    // person's where the system refused them, ours where DanyWhere's own
    // way of pressing keys broke.
    #[test]
    fn a_failed_paste_of_the_keys_way_is_sorted_as_the_dictation_s() {
        use danywhere_core::insertion::InsertError;
        use danywhere_core::notices::NoticeCause;
        for error in [
            InsertError::from("the system refused the keys"),
            InsertError::ours("Invalid paste method for clipboard paste: Direct"),
        ] {
            let keys = notice_for(&Why::PasteFailed(error.origin()), None);
            let dictation = Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation)
                .with_origin(error.origin());
            assert_eq!(keys.code, NoticeCode::PasteFailed);
            assert_eq!(keys.cause, dictation.cause, "{error}");
            assert_eq!(
                keys.cause,
                if error.ours {
                    NoticeCause::App
                } else {
                    NoticeCause::Person
                },
                "{error}"
            );
        }
    }
}
