use super::{
    append_of_last, begin_input_source, clipboard_notice_duration, copies_dictation_to_clipboard,
    delivery_for, dictation_notice, dictation_target, dictation_target_with,
    dictation_waits_for_user, goes_into_app_in_front, insertion, inserts_through_input_method,
    overlay_after, overlay_after_dictation, paste_last, plays_waiting_sound, sound_after_dictation,
    text_to_copy, Delivery, DictationEnd, DictationNotice, DictationTarget, FrontWindow,
    InputSourceHold, Insertion, InsertionContext, PasteLastOutcome, PasteLastPorts,
};
use crate::accessibility_choice::testing::{with_choice, with_system_trusted, STATES};
use crate::append_text::AppendKey;
use crate::dictation_flow::TranscriptionOutcome;
use crate::end_keys::EndKey;
use crate::history_entry::HistoryEntry;
use crate::insertion::testing::{inserted, FakeInputMethod, ImCall};
use crate::insertion::PasteOutcome;
use crate::insertion::{InputMethod, InsertFailure, Inserted};
use crate::profile_redo::ForInsert;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, ClipboardHandling, PasteMethod};
use crate::sound_type::SoundType;
use crate::surface::testing::{RecordingSurface, SurfaceCall};
use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A new installation's settings with the two built-in ends these tests
/// are written against (`end_keys::with_builtin_ends`): macOS has other
/// factory ends since 2026-11-24.
fn get_default_settings() -> AppSettings {
    crate::end_keys::with_builtin_ends(crate::settings::get_default_settings())
}

/// [`get_default_settings`] as onboarding's "Continue without
/// Accessibility" leaves them.
fn settings_without_accessibility() -> AppSettings {
    crate::end_keys::with_builtin_ends(
        crate::accessibility_choice::testing::settings_without_accessibility(),
    )
}

/// `settings` with the feedback sounds switched on (they're off by
/// default) and the done sound as given.
fn with_sounds(mut settings: AppSettings, done_sound: bool) -> AppSettings {
    settings.audio_feedback = true;
    settings.done_sound = done_sound;
    settings
}

/// A dictation whose text was delivered, with nothing else going on.
fn delivered() -> DictationEnd {
    DictationEnd {
        outcome: TranscriptionOutcome::Typed,
        cancelled: false,
        inserted_by_service: false,
        inserted_by_input_method: false,
        put_on_clipboard: false,
        owns_ui: true,
    }
}

// DanyWhere: the overlay after a dictation goes through the `Surface`
// port (1d2); the shortcut is looked up only for the "ready" notice.
#[test]
fn the_overlay_after_a_dictation_shows_its_notice_or_goes() {
    let surface = RecordingSurface::default();
    let second = std::time::Duration::from_secs(1);
    super::show_overlay_after(
        &surface,
        Some((DictationNotice::OnClipboard, second)),
        || panic!("no shortcut needed"),
    );
    super::show_overlay_after(
        &surface,
        Some((DictationNotice::ReadyToInsert, second)),
        || Some("⌃⇧V".to_string()),
    );
    super::show_overlay_after(&surface, None, || panic!("no shortcut needed"));
    assert_eq!(
        surface.take(),
        vec![
            SurfaceCall::ClipboardNotice(second),
            SurfaceCall::ReadyNotice(Some("⌃⇧V".to_string()), second),
            SurfaceCall::HideOverlay
        ]
    );
}

#[test]
fn the_done_sound_is_on_by_default() {
    assert!(get_default_settings().done_sound);
}

#[test]
fn a_pasted_dictation_ends_with_the_done_sound() {
    // Post-processed or not: this is decided once the text is pasted,
    // after post-processing; a failed post-processing pastes the raw
    // transcript and ends the same way.
    let settings = with_sounds(get_default_settings(), true);
    assert_eq!(
        sound_after_dictation(&settings, true, delivered()),
        Some(SoundType::Done)
    );
}

#[test]
fn a_dictation_left_on_the_clipboard_ends_with_the_done_sound_only() {
    // Without the service a dictation without Accessibility waits on the
    // clipboard; the done sound replaces the waiting sound.
    let settings = with_sounds(settings_without_accessibility(), true);
    assert_eq!(
        sound_after_dictation(&settings, false, delivered()),
        Some(SoundType::Done)
    );
}

#[test]
fn a_dictation_waiting_for_the_service_ends_with_the_done_sound_only() {
    let settings = with_sounds(settings_without_accessibility(), true);
    assert_eq!(
        sound_after_dictation(&settings, true, delivered()),
        Some(SoundType::Done)
    );
}

#[test]
fn a_dictation_the_service_inserted_ends_with_the_done_sound() {
    let settings = with_sounds(settings_without_accessibility(), true);
    let end = DictationEnd {
        inserted_by_service: true,
        ..delivered()
    };
    assert_eq!(
        sound_after_dictation(&settings, true, end),
        Some(SoundType::Done)
    );
}

#[test]
fn a_dictation_copy_last_put_on_the_clipboard_ends_with_the_done_sound_only() {
    let end = DictationEnd {
        put_on_clipboard: true,
        ..delivered()
    };
    for settings in [get_default_settings(), settings_without_accessibility()] {
        assert_eq!(
            sound_after_dictation(&with_sounds(settings, true), true, end),
            Some(SoundType::Done)
        );
    }
}

#[test]
fn a_dictation_kept_only_in_the_history_ends_with_the_done_sound() {
    let mut settings = with_sounds(get_default_settings(), true);
    settings.paste_method = PasteMethod::None;
    settings.clipboard_handling = ClipboardHandling::DontModify;
    assert_eq!(
        sound_after_dictation(&settings, true, delivered()),
        Some(SoundType::Done)
    );
}

#[test]
fn no_sound_when_the_text_could_not_be_pasted() {
    let end = DictationEnd {
        outcome: TranscriptionOutcome::Failed,
        ..delivered()
    };
    for done_sound in [true, false] {
        for settings in [get_default_settings(), settings_without_accessibility()] {
            assert_eq!(
                sound_after_dictation(&with_sounds(settings, done_sound), true, end),
                None
            );
        }
    }
}

#[test]
fn no_sound_when_nothing_came_out() {
    for outcome in [TranscriptionOutcome::Empty, TranscriptionOutcome::Silent] {
        let end = DictationEnd {
            outcome,
            ..delivered()
        };
        for settings in [get_default_settings(), settings_without_accessibility()] {
            assert_eq!(
                sound_after_dictation(&with_sounds(settings, true), true, end),
                None
            );
        }
    }
}

#[test]
fn no_sound_after_escape() {
    let end = DictationEnd {
        cancelled: true,
        ..delivered()
    };
    for done_sound in [true, false] {
        for settings in [get_default_settings(), settings_without_accessibility()] {
            assert_eq!(
                sound_after_dictation(&with_sounds(settings, done_sound), true, end),
                None
            );
        }
    }
}

#[test]
fn no_sound_once_a_newer_dictation_has_started() {
    let end = DictationEnd {
        owns_ui: false,
        ..delivered()
    };
    for done_sound in [true, false] {
        assert_eq!(
            sound_after_dictation(
                &with_sounds(settings_without_accessibility(), done_sound),
                true,
                end
            ),
            None
        );
    }
}

#[test]
fn with_the_done_sound_off_only_a_waiting_dictation_plays_the_waiting_sound() {
    let pasted = with_sounds(get_default_settings(), false);
    assert_eq!(sound_after_dictation(&pasted, true, delivered()), None);
    let copied = DictationEnd {
        put_on_clipboard: true,
        ..delivered()
    };
    assert_eq!(
        sound_after_dictation(&pasted, true, copied),
        Some(SoundType::Clipboard)
    );
    let waiting = with_sounds(settings_without_accessibility(), false);
    assert_eq!(
        sound_after_dictation(&waiting, true, delivered()),
        Some(SoundType::Clipboard)
    );
    assert_eq!(
        sound_after_dictation(&waiting, false, delivered()),
        Some(SoundType::Clipboard)
    );
    let inserted = DictationEnd {
        inserted_by_service: true,
        ..delivered()
    };
    assert_eq!(sound_after_dictation(&waiting, true, inserted), None);
}

#[test]
fn no_sound_at_all_while_audio_feedback_is_off() {
    for done_sound in [true, false] {
        for settings in [get_default_settings(), settings_without_accessibility()] {
            let mut settings = with_sounds(settings, done_sound);
            settings.audio_feedback = false;
            assert_eq!(sound_after_dictation(&settings, true, delivered()), None);
            let copied = DictationEnd {
                put_on_clipboard: true,
                ..delivered()
            };
            assert_eq!(sound_after_dictation(&settings, true, copied), None);
        }
    }
}

#[test]
fn a_dictation_copied_with_accessibility_plays_the_waiting_sound() {
    // "Copy Last Transcript" ended it: it waits on the clipboard.
    assert!(plays_waiting_sound(&get_default_settings(), true, true));
}

#[test]
fn a_pasted_dictation_plays_no_waiting_sound() {
    assert!(!plays_waiting_sound(&get_default_settings(), true, false));
}

#[test]
fn a_dictation_without_accessibility_plays_the_waiting_sound_once_in_any_case() {
    assert!(plays_waiting_sound(
        &settings_without_accessibility(),
        true,
        false
    ));
    assert!(plays_waiting_sound(
        &settings_without_accessibility(),
        true,
        true
    ));
}

#[test]
fn a_dictation_without_accessibility_waits_for_the_insert_service() {
    assert_eq!(
        dictation_target(&settings_without_accessibility(), true),
        DictationTarget::InsertService
    );
}

#[test]
fn without_the_insert_service_a_dictation_without_accessibility_goes_to_the_clipboard() {
    assert_eq!(
        dictation_target(&settings_without_accessibility(), false),
        DictationTarget::Clipboard
    );
}

#[test]
fn a_dictation_is_pasted_when_pasting_is_available() {
    assert_eq!(
        dictation_target(&get_default_settings(), true),
        DictationTarget::Pasted
    );
}

#[test]
fn a_dictation_with_pasting_off_and_no_copy_stays_in_the_history() {
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::None;
    settings.clipboard_handling = ClipboardHandling::DontModify;
    assert_eq!(
        dictation_target(&settings, true),
        DictationTarget::HistoryOnly
    );
}

#[test]
fn a_dictation_waiting_for_the_service_stays_off_the_clipboard() {
    // Installations from before the service stored CopyToClipboard with
    // the no-Accessibility mode; the dictation must not go there anyway.
    let settings = settings_without_accessibility();
    assert_eq!(
        settings.clipboard_handling,
        ClipboardHandling::CopyToClipboard
    );
    assert!(!copies_dictation_to_clipboard(&settings, true));
}

#[test]
fn without_the_service_a_dictation_without_accessibility_is_still_copied() {
    assert!(copies_dictation_to_clipboard(
        &settings_without_accessibility(),
        false
    ));
}

#[test]
fn a_pasted_dictation_is_copied_only_when_set_so() {
    let mut settings = get_default_settings();
    settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
    assert!(copies_dictation_to_clipboard(&settings, true));
    settings.clipboard_handling = ClipboardHandling::DontModify;
    assert!(!copies_dictation_to_clipboard(&settings, true));
}

#[test]
fn the_ready_notice_follows_a_dictation_for_the_service() {
    assert_eq!(
        dictation_notice(&settings_without_accessibility(), true),
        Some(DictationNotice::ReadyToInsert)
    );
}

#[test]
fn the_clipboard_notice_follows_a_dictation_left_on_the_clipboard() {
    assert_eq!(
        dictation_notice(&settings_without_accessibility(), false),
        Some(DictationNotice::OnClipboard)
    );
}

#[test]
fn no_notice_after_a_pasted_dictation_even_with_the_service() {
    assert_eq!(dictation_notice(&get_default_settings(), true), None);
}

#[test]
fn the_waiting_sound_plays_for_the_service_and_the_clipboard() {
    assert!(dictation_waits_for_user(
        &settings_without_accessibility(),
        true
    ));
    assert!(dictation_waits_for_user(
        &settings_without_accessibility(),
        false
    ));
    assert!(!dictation_waits_for_user(&get_default_settings(), true));
}

#[test]
fn paste_last_transcript_still_uses_the_clipboard_with_the_service() {
    // The user's decision (2026-11-11): without Accessibility, "Paste Last
    // Transcript" is the way to get the dictation onto the clipboard.
    assert_eq!(
        delivery_for(&settings_without_accessibility()),
        Delivery::Clipboard
    );
}

#[test]
fn shows_the_clipboard_notice_for_the_configured_time() {
    let mut settings = get_default_settings();
    assert_eq!(
        clipboard_notice_duration(&settings),
        Some(Duration::from_millis(2500))
    );
    settings.clipboard_notice_ms = 1300;
    assert_eq!(
        clipboard_notice_duration(&settings),
        Some(Duration::from_millis(1300))
    );
}

#[test]
fn a_notice_time_of_zero_switches_the_notice_off() {
    let mut settings = get_default_settings();
    settings.clipboard_notice_ms = 0;
    assert_eq!(clipboard_notice_duration(&settings), None);
}

#[test]
fn no_notice_after_a_pasted_dictation() {
    assert_eq!(dictation_notice(&get_default_settings(), false), None);
}

#[test]
fn the_overlay_after_a_dictation_says_where_it_waits_for_the_notice_time() {
    let time = Duration::from_millis(2500);
    let waiting = settings_without_accessibility();
    assert_eq!(
        overlay_after_dictation(&waiting, true),
        Some((DictationNotice::ReadyToInsert, time))
    );
    assert_eq!(
        overlay_after_dictation(&waiting, false),
        Some((DictationNotice::OnClipboard, time))
    );
    assert_eq!(overlay_after_dictation(&get_default_settings(), true), None);
    // The notice switched off: the overlay just hides.
    let mut silent = waiting;
    silent.clipboard_notice_ms = 0;
    assert_eq!(overlay_after_dictation(&silent, true), None);
    assert_eq!(overlay_after_dictation(&silent, false), None);
}

#[test]
fn notice_only_if_the_dictation_really_is_on_the_clipboard() {
    // Pasting switched off by hand, with Accessibility: no service.
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::None;
    settings.clipboard_handling = ClipboardHandling::DontModify;
    assert_eq!(dictation_notice(&settings, true), None);
    assert!(!dictation_waits_for_user(&settings, true));
    settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
    assert_eq!(
        dictation_notice(&settings, true),
        Some(DictationNotice::OnClipboard)
    );
}

#[test]
fn pastes_when_pasting_is_available() {
    assert_eq!(delivery_for(&get_default_settings()), Delivery::Paste);
}

#[test]
fn uses_the_clipboard_without_accessibility() {
    assert_eq!(
        delivery_for(&settings_without_accessibility()),
        Delivery::Clipboard
    );
}

#[test]
fn uses_the_clipboard_when_pasting_is_switched_off() {
    let mut settings = get_default_settings();
    settings.paste_method = PasteMethod::None;
    assert_eq!(delivery_for(&settings), Delivery::Clipboard);
}

#[test]
fn uses_the_clipboard_when_accessibility_was_skipped() {
    // Even if pasting is configured again later, there is no permission to
    // simulate the paste keystroke.
    let mut settings = with_choice(get_default_settings(), true);
    settings.paste_method = PasteMethod::CtrlV;
    assert_eq!(delivery_for(&settings), Delivery::Clipboard);
}

#[test]
fn an_external_script_pastes_without_accessibility_too() {
    // DanyWhere: the script pastes by its own means; only the methods
    // that send keystrokes need the permission (`clipboard::sends_keys`).
    for (skipped, trusted) in STATES {
        let mut settings = with_choice(get_default_settings(), skipped);
        settings.paste_method = PasteMethod::ExternalScript;
        assert_eq!(
            with_system_trusted(trusted, || delivery_for(&settings)),
            Delivery::Paste,
            "skipped {skipped}, trusted {trusted}"
        );
    }
}

#[test]
fn pastes_unless_the_user_chose_to_go_without_whatever_macos_answers() {
    for (skipped, trusted) in STATES {
        let mut settings = with_choice(get_default_settings(), skipped);
        settings.paste_method = PasteMethod::CtrlV;
        let expected = if skipped {
            Delivery::Clipboard
        } else {
            Delivery::Paste
        };
        assert_eq!(
            with_system_trusted(trusted, || delivery_for(&settings)),
            expected,
            "skipped {skipped}, trusted {trusted}"
        );
    }
}

#[test]
fn a_dictation_waits_for_the_service_when_the_user_chose_to_go_without() {
    for (skipped, trusted) in STATES {
        let mut settings = with_choice(get_default_settings(), skipped);
        settings.paste_method = PasteMethod::CtrlV;
        settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
        let (with_service, without_service) = if skipped {
            (DictationTarget::InsertService, DictationTarget::Clipboard)
        } else {
            (DictationTarget::Pasted, DictationTarget::Pasted)
        };
        let state = format!("skipped {skipped}, trusted {trusted}");
        with_system_trusted(trusted, || {
            assert_eq!(dictation_target(&settings, true), with_service, "{state}");
            assert_eq!(
                dictation_target(&settings, false),
                without_service,
                "{state}"
            );
        });
    }
}

fn with_append(append_text: &str) -> AppSettings {
    AppSettings {
        end_keys: crate::end_keys::builtin(append_text, false),
        ..get_default_settings()
    }
}

// User, 2026-11-16 ("Ja" to: should Copy Last Transcript copy the
// "Append" text too, as Insert Last Dictation inserts it?).
#[test]
fn copy_last_transcript_copies_the_append_text_too() {
    let settings = with_append(r"\s[XYZ]");
    assert_eq!(text_to_copy("Hallo".into(), &settings, None), "Hallo [XYZ]");
    let settings = with_append(r"\nMfG");
    assert_eq!(text_to_copy("Hallo".into(), &settings, None), "Hallo\nMfG");
}

#[test]
fn copy_last_transcript_copies_no_key_press() {
    // A key press has nowhere to go on the clipboard: only the text.
    let settings = with_append(r"\s{Enter}");
    assert_eq!(text_to_copy("Hallo".into(), &settings, None), "Hallo ");
}

#[test]
fn copy_last_transcript_takes_the_append_text_of_the_end_it_ended_with() {
    let settings = with_append(r"\s");
    let ended_with = crate::end_keys::EndKey {
        id: "mfg".to_string(),
        name: "MfG".to_string(),
        append_text: r"\nMfG".to_string(),
        ..Default::default()
    };
    assert_eq!(
        text_to_copy("Hallo".into(), &settings, Some(&ended_with)),
        "Hallo\nMfG"
    );
    assert_eq!(text_to_copy("Hallo".into(), &settings, None), "Hallo ");
}

#[test]
fn a_pasted_dictation_or_one_a_call_waits_for_goes_into_the_app_in_front() {
    // The input source isn't added.
    let alone = InsertionContext {
        service_available: true,
        ..InsertionContext::default()
    };
    let called = InsertionContext {
        call_waiting: true,
        ..alone
    };
    let pasting = get_default_settings();
    assert!(goes_into_app_in_front(&pasting, alone));
    let waiting = settings_without_accessibility();
    assert!(!goes_into_app_in_front(&waiting, alone));
    assert!(goes_into_app_in_front(&waiting, called));
    let mut waiting = with_choice(waiting, false);
    waiting.paste_method = PasteMethod::None;
    assert!(!goes_into_app_in_front(&waiting, alone));
}

#[test]
fn copy_last_transcript_without_append_copies_the_dictation() {
    assert_eq!(
        text_to_copy("Hallo".into(), &with_append(""), None),
        "Hallo"
    );
}

// -----------------------------------------------------------------------
// "Paste Last Transcript" (`paste_last`)
// -----------------------------------------------------------------------

/// What "Paste Last Transcript" did through its ports.
#[derive(Debug, Clone, PartialEq)]
enum Did {
    /// Pasted `text` with the paste method of the values it went with,
    /// then `append`.
    Pasted {
        text: String,
        method: PasteMethod,
        append: String,
    },
    /// Put `text` on the clipboard; the notice time of the values it
    /// went with, or `None` without the notice.
    OnClipboard {
        text: String,
        notice_ms: Option<u64>,
    },
    /// A call of DanyWhere's input method.
    InputMethod(ImCall),
    /// Asked for the place the text is about to go into.
    KeyWindow,
    /// Sent the "Append" value's key presses.
    Keys(Vec<AppendKey>),
}

/// Ports for `paste_last` that record what it did.
struct FakePasteLast {
    settings: AppSettings,
    dictation_values: Option<ProfileValues>,
    app_in_front: Option<ForInsert>,
    ended_with: Option<EndKey>,
    paste_result: Result<PasteOutcome, String>,
    asked_app_in_front: Cell<usize>,
    did: Arc<Mutex<Vec<Did>>>,
    /// A recording or its transcription is under way.
    dictating: Cell<bool>,
    /// A recording starts while the copy waits for a paste under way.
    recording_starts_during_copy: bool,
    /// How many clipboard sounds played.
    sounds: Cell<usize>,
    /// The user has added DanyWhere's input source.
    input_method_added: bool,
    /// What inserting through it gives while it is added.
    input_method_insert: Result<Inserted, InsertFailure>,
    /// The entries whose text went in, with their text pieces.
    went_in: Mutex<Vec<i64>>,
}

impl FakePasteLast {
    /// The profile in use pastes with `method`; choosing the profile by
    /// application is off.
    fn in_use(method: PasteMethod) -> Self {
        let mut settings = get_default_settings();
        settings.paste_method = method;
        Self {
            settings,
            dictation_values: None,
            app_in_front: None,
            ended_with: None,
            paste_result: Ok(PasteOutcome::Pasted),
            asked_app_in_front: Cell::new(0),
            did: Arc::default(),
            dictating: Cell::new(false),
            recording_starts_during_copy: false,
            sounds: Cell::new(0),
            input_method_added: false,
            input_method_insert: inserted(),
            went_in: Mutex::default(),
        }
    }

    /// Choosing the profile by application is on, and the profile of
    /// the application in front pastes with `method`.
    fn app_in_front(mut self, method: PasteMethod) -> Self {
        self.app_in_front = Some(app_profile(method, None));
        self
    }

    fn did(&self) -> Vec<Did> {
        self.did.lock().unwrap().clone()
    }

    /// The settings the text went with: the stored ones with `values`.
    fn with(&self, values: Option<&ProfileValues>) -> AppSettings {
        crate::app_profiles::with_values(&self.settings, values)
    }
}

impl PasteLastPorts for FakePasteLast {
    fn settings(&self) -> AppSettings {
        self.settings.clone()
    }

    fn text_went_in(&self, entry_id: i64) {
        self.went_in.lock().unwrap().push(entry_id);
    }

    fn dictation_values(&self) -> Option<ProfileValues> {
        self.dictation_values.clone()
    }

    fn for_app_in_front(&self, _entry: &HistoryEntry) -> Option<ForInsert> {
        self.asked_app_in_front
            .set(self.asked_app_in_front.get() + 1);
        self.app_in_front.clone()
    }

    fn ended_with(&self, _entry_id: i64) -> Option<EndKey> {
        self.ended_with.clone()
    }

    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, String> {
        self.did.lock().unwrap().push(Did::Pasted {
            text,
            method: self.with(values.as_ref()).paste_method,
            append: append_text.to_string(),
        });
        self.paste_result.clone()
    }

    fn put_on_clipboard(&self, text: String) -> Result<bool, String> {
        if self.recording_starts_during_copy {
            self.dictating.set(true);
        }
        self.did.lock().unwrap().push(Did::OnClipboard {
            text,
            notice_ms: None,
        });
        Ok(true)
    }

    fn clipboard_feedback(&self, values: Option<ProfileValues>, sound: bool, notice: bool) {
        if sound {
            self.sounds.set(self.sounds.get() + 1);
        }
        if let Some(Did::OnClipboard { notice_ms, .. }) = self.did.lock().unwrap().last_mut() {
            *notice_ms = notice.then(|| self.with(values.as_ref()).clipboard_notice_ms);
        }
    }

    fn dictating(&self) -> bool {
        self.dictating.get()
    }

    fn input_method(&self) -> Arc<dyn InputMethod> {
        let did = Arc::clone(&self.did);
        Arc::new(FakeInputMethod::new(
            self.input_method_added,
            self.input_method_insert.clone(),
            move |call| did.lock().unwrap().push(Did::InputMethod(call)),
        ))
    }

    fn key_window(&self) -> Option<FrontWindow> {
        self.did.lock().unwrap().push(Did::KeyWindow);
        Some(FrontWindow::named("the application in front"))
    }

    fn press_keys(&self, keys: Vec<AppendKey>, window: Option<FrontWindow>) -> Result<(), String> {
        assert!(window.is_some(), "the keys get the place");
        self.did.lock().unwrap().push(Did::Keys(keys));
        Ok(())
    }
}

/// The notice time of the profile of the application in front, unlike
/// the profile in use's (2500 ms by default).
const APP_NOTICE_MS: u64 = 1300;
/// The "Append" text of the end the text takes in that profile.
const APP_APPEND: &str = r"\s[app]";

/// The profile of the application in front: pastes with `method`, and
/// `redone` is the text redone for it, if any.
fn app_profile(method: PasteMethod, redone: Option<&str>) -> ForInsert {
    let mut values = ProfileValues::from_settings(&get_default_settings());
    values.paste_method = method;
    values.clipboard_notice_ms = APP_NOTICE_MS;
    ForInsert {
        text: redone.map(str::to_string),
        values,
        end: EndKey {
            id: "app".to_string(),
            append_text: APP_APPEND.to_string(),
            ..Default::default()
        },
        post_process_failure: None,
        other_profile: true,
        carried: None,
    }
}

fn last_entry() -> HistoryEntry {
    crate::history_versions::test_entry(Vec::new())
}

fn paste_last_with(ports: &FakePasteLast) -> PasteLastOutcome {
    paste_last_text(ports, true)
}

/// "Hallo" as the entry's text, its text pieces in it if `pieces_in`.
fn paste_last_text(ports: &FakePasteLast, pieces_in: bool) -> PasteLastOutcome {
    paste_last(
        ports,
        &last_entry(),
        crate::history_versions::EntryText {
            text: "Hallo".to_string(),
            pieces_in,
        },
    )
}

#[test]
fn paste_last_uses_up_no_piece_its_text_doesnt_hold() {
    // The insertion failed and gave the pieces back, the person mended a
    // word, or the post-processing failed: the entry's text is without
    // them, so they stay collected, pasted or on the clipboard alike.
    for method in [PasteMethod::CtrlV, PasteMethod::None] {
        let ports = FakePasteLast::in_use(method);
        paste_last_text(&ports, false);
        assert!(ports.went_in.lock().unwrap().is_empty(), "{method:?}");
    }
    // Inserted as it is in the application in front's profile: the same.
    let ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::CtrlV);
    paste_last_text(&ports, false);
    assert!(ports.went_in.lock().unwrap().is_empty());
}

#[test]
fn paste_last_uses_up_the_entrys_text_pieces_only_where_its_text_with_them_went_in() {
    let id = last_entry().id;
    // Pasted, or on the clipboard: they went with it.
    for method in [PasteMethod::CtrlV, PasteMethod::None] {
        let ports = FakePasteLast::in_use(method);
        paste_last_with(&ports);
        assert_eq!(*ports.went_in.lock().unwrap(), [id], "{method:?}");
    }
    // A window that takes nothing, or a paste that failed: they stay.
    for result in [Ok(PasteOutcome::Blocked), Err("no".to_string())] {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
        ports.paste_result = result.clone();
        paste_last_with(&ports);
        assert!(ports.went_in.lock().unwrap().is_empty(), "{result:?}");
    }
    // Redone for the application in front, whose post-processing failed:
    // what was spoken went in alone.
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::CtrlV);
    if let Some(insert) = ports.app_in_front.as_mut() {
        insert.post_process_failure =
            Some(crate::post_process_failure::PostProcessFailure::unknown());
    }
    paste_last_with(&ports);
    assert!(ports.went_in.lock().unwrap().is_empty());
}

#[test]
fn paste_last_pastes_with_the_profile_in_use_without_profiles_by_app() {
    let ports = FakePasteLast::in_use(PasteMethod::CtrlShiftV);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![Did::Pasted {
            text: "Hallo".to_string(),
            method: PasteMethod::CtrlShiftV,
            append: append_of_last(&ports.settings, None),
        }]
    );
}

#[test]
fn paste_last_with_pasting_off_and_no_profiles_by_app_puts_it_on_the_clipboard() {
    let ports = FakePasteLast::in_use(PasteMethod::None);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo".to_string(),
            notice_ms: Some(2500),
        }]
    );
}

#[test]
fn paste_last_takes_the_append_text_of_the_end_the_dictation_ended_with() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.ended_with = Some(EndKey {
        id: "mfg".to_string(),
        append_text: r"\nMfG".to_string(),
        ..Default::default()
    });
    paste_last_with(&ports);
    assert_eq!(
        ports.did(),
        vec![Did::Pasted {
            text: "Hallo".to_string(),
            method: PasteMethod::CtrlV,
            append: r"\nMfG".to_string(),
        }]
    );
}

#[test]
fn paste_last_pastes_a_redone_text_with_the_values_and_end_of_the_app_in_front() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.app_in_front = Some(app_profile(PasteMethod::CtrlShiftV, Some("Redone")));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![Did::Pasted {
            text: "Redone".to_string(),
            method: PasteMethod::CtrlShiftV,
            append: APP_APPEND.to_string(),
        }]
    );
}

/// The last dictation was held into Mail, where letting go of its key ends
/// nothing: it ended as in the defaults, the profile in use, and is Mail's
/// (`MadeWith::as_it_began`). "Paste Last Transcript" in Mail goes by Mail's
/// paste method, with the "Append" text of the end it ended with, and asks
/// nobody again; the dictation itself goes in with the values it was made with.
#[test]
fn paste_last_goes_by_the_profile_in_front_after_a_dictation_that_ended_as_it_began() {
    use crate::profile_redo::testing::FakeRedo;
    use crate::profile_redo::{for_insert, for_insert_outside_dictation, MadeWith};
    let pasted = Did::Pasted {
        text: "Hallo".to_string(),
        method: PasteMethod::CtrlShiftV,
        append: r"\nMfG".to_string(),
    };
    let copied = Did::OnClipboard {
        text: "Hallo\nMfG".to_string(),
        notice_ms: Some(2500),
    };
    for (method, goes) in [
        (PasteMethod::CtrlShiftV, pasted),
        (PasteMethod::None, copied),
    ] {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
        let settings = &mut ports.settings;
        crate::profiles::ensure_profiles(settings);
        settings.profile_auto_by_app = true;
        let mut mail = crate::profiles::profile_for_test(settings, "mail", "Mail", |values| {
            values.paste_method = method;
        });
        mail.apps = vec!["com.apple.mail".to_string()];
        settings.profiles.push(mail.clone());
        let entry = last_entry();
        let made = MadeWith {
            entry_id: entry.id,
            profile_id: mail.id,
            values: mail.values,
            end: EndKey {
                append_text: r"\nMfG".to_string(),
                ..Default::default()
            },
            instruction_key: false,
            misheard: false,
            session: None,
            pause: false,
            choice: None,
            spoken: false,
            ended_through: None,
            post_processed: None,
            as_it_began: true,
        };
        ports.ended_with = Some(made.end.clone());
        let redo = FakeRedo::new(ports.settings.clone(), Some("com.apple.mail"), Some(made));
        ports.app_in_front = for_insert_outside_dictation(&redo, &entry);
        paste_last_with(&ports);
        assert_eq!(ports.did(), vec![goes], "{method:?}");
        assert_eq!(for_insert(&redo, &entry, &ports.settings, &|_| {}), None);
        assert!(redo.take().is_empty(), "{method:?}: nobody is asked");
    }
}

#[test]
fn paste_last_says_when_the_paste_was_blocked_or_failed() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.paste_result = Ok(PasteOutcome::Blocked);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Blocked);
    ports.paste_result = Err("no input".to_string());
    assert_eq!(
        paste_last_with(&ports),
        PasteLastOutcome::Failed("no input".to_string())
    );
}

#[test]
fn without_accessibility_paste_last_puts_it_on_the_clipboard_without_a_redo() {
    // C3: without Accessibility every paste method counts as "None"; the
    // application in front isn't looked at, so nothing is redone.
    for (skipped, trusted) in STATES {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::CtrlV);
        ports.settings = with_choice(ports.settings, skipped);
        let state = format!("skipped {skipped}, trusted {trusted}");
        let outcome = with_system_trusted(trusted, || paste_last_with(&ports));
        if skipped {
            assert_eq!(outcome, PasteLastOutcome::OnClipboard, "{state}");
            assert_eq!(
                ports.did(),
                vec![Did::OnClipboard {
                    text: "Hallo".to_string(),
                    notice_ms: Some(2500),
                }],
                "{state}"
            );
            assert_eq!(ports.asked_app_in_front.get(), 0, "{state}");
        } else {
            assert_eq!(outcome, PasteLastOutcome::Pasted, "{state}");
            assert_eq!(
                ports.did(),
                vec![Did::Pasted {
                    text: "Hallo".to_string(),
                    method: PasteMethod::CtrlV,
                    append: APP_APPEND.to_string(),
                }],
                "{state}"
            );
        }
    }
}

// Until 2026-11-23 the profile in use decided whether to paste, and the
// text went with the values of the application in front's: when that
// profile didn't paste, nothing visible happened and the log said
// "Pasted". It decides with the values the text goes with now, as a
// dictation does (C3). A text put on the clipboard carries the "Append"
// text of its end, as a dictation's does (user, 2026-11-23).

#[test]
fn paste_last_puts_it_on_the_clipboard_when_the_app_in_front_s_profile_does_not_paste() {
    let ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::None);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo [app]".to_string(),
            notice_ms: Some(APP_NOTICE_MS),
        }]
    );
}

#[test]
fn paste_last_pastes_with_the_app_in_front_s_method_when_only_its_profile_pastes() {
    let ports = FakePasteLast::in_use(PasteMethod::None).app_in_front(PasteMethod::CtrlShiftV);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![Did::Pasted {
            text: "Hallo".to_string(),
            method: PasteMethod::CtrlShiftV,
            append: APP_APPEND.to_string(),
        }]
    );
}

#[test]
fn paste_last_puts_a_text_redone_for_the_app_in_front_on_the_clipboard() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.app_in_front = Some(app_profile(PasteMethod::None, Some("Redone")));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Redone [app]".to_string(),
            notice_ms: Some(APP_NOTICE_MS),
        }]
    );
}

#[test]
fn paste_last_shows_no_clipboard_notice_over_a_failed_post_processing() {
    // As after a dictation, the failure's notice stays on the overlay.
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    let mut insert = app_profile(PasteMethod::None, Some("Transcript"));
    insert.post_process_failure = Some(crate::post_process_failure::PostProcessFailure::unknown());
    ports.app_in_front = Some(insert);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Transcript [app]".to_string(),
            notice_ms: None,
        }]
    );
}

#[test]
fn paste_last_follows_the_app_in_front_s_profile_that_does_not_paste_in_every_state() {
    for (skipped, trusted) in STATES {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::None);
        ports.settings = with_choice(ports.settings, skipped);
        let state = format!("skipped {skipped}, trusted {trusted}");
        let outcome = with_system_trusted(trusted, || paste_last_with(&ports));
        assert_eq!(outcome, PasteLastOutcome::OnClipboard, "{state}");
        // Without Accessibility the application in front isn't looked
        // at: the profile in use's notice, and the "Append" text of the
        // end a text takes that no end chose (none by default).
        let (text, notice_ms) = if skipped {
            ("Hallo", 2500)
        } else {
            ("Hallo [app]", APP_NOTICE_MS)
        };
        assert_eq!(
            ports.did(),
            vec![Did::OnClipboard {
                text: text.to_string(),
                notice_ms: Some(notice_ms),
            }],
            "{state}"
        );
    }
}

#[test]
fn paste_last_follows_the_app_in_front_s_profile_that_pastes_in_every_state() {
    for (skipped, trusted) in STATES {
        let mut ports =
            FakePasteLast::in_use(PasteMethod::None).app_in_front(PasteMethod::CtrlShiftV);
        ports.settings = with_choice(ports.settings, skipped);
        let state = format!("skipped {skipped}, trusted {trusted}");
        let outcome = with_system_trusted(trusted, || paste_last_with(&ports));
        if skipped {
            assert_eq!(outcome, PasteLastOutcome::OnClipboard, "{state}");
            assert_eq!(
                ports.did(),
                vec![Did::OnClipboard {
                    text: "Hallo".to_string(),
                    notice_ms: Some(2500),
                }],
                "{state}"
            );
            assert_eq!(ports.asked_app_in_front.get(), 0, "{state}");
        } else {
            assert_eq!(outcome, PasteLastOutcome::Pasted, "{state}");
            assert_eq!(
                ports.did(),
                vec![Did::Pasted {
                    text: "Hallo".to_string(),
                    method: PasteMethod::CtrlShiftV,
                    append: APP_APPEND.to_string(),
                }],
                "{state}"
            );
        }
    }
}

#[test]
fn paste_last_during_a_recording_leaves_its_overlay_and_microphone_alone() {
    // DanyWhere: the overlay and the microphone belong to the recording,
    // so a text that goes on the clipboard then goes without the sound
    // and the notice; outside a recording it has both. Asked once the text
    // is there: the copy may wait for a paste, and a recording that starts
    // meanwhile has the overlay and the microphone by then.
    for (dictating, starts_during_copy) in [(false, false), (true, false), (false, true)] {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::None);
        ports.dictating.set(dictating);
        ports.recording_starts_during_copy = starts_during_copy;
        let quiet = dictating || starts_during_copy;
        assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
        let did = ports.did();
        assert!(
            matches!(
                did.as_slice(),
                [Did::OnClipboard { notice_ms, .. }] if notice_ms.is_some() != quiet
            ),
            "dictating {dictating}, starts during the copy {starts_during_copy}: {did:?}"
        );
        assert_eq!(
            ports.sounds.get(),
            usize::from(!quiet),
            "dictating {dictating}, starts during the copy {starts_during_copy}"
        );
    }
}

#[test]
fn paste_last_decides_with_the_values_of_a_dictation_in_progress() {
    // Without profiles by application the text goes with the values of
    // a dictation in progress whose profile isn't the active one.
    let mut values = ProfileValues::from_settings(&get_default_settings());
    values.paste_method = PasteMethod::None;
    values.clipboard_notice_ms = 1700;
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.dictation_values = Some(values.clone());
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo".to_string(),
            notice_ms: Some(1700),
        }]
    );

    values.paste_method = PasteMethod::CtrlShiftV;
    let mut ports = FakePasteLast::in_use(PasteMethod::None);
    ports.dictation_values = Some(values);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![Did::Pasted {
            text: "Hallo".to_string(),
            method: PasteMethod::CtrlShiftV,
            append: append_of_last(&ports.settings, None),
        }]
    );
}

// User, 2026-11-23 ("gleich machen"): a text "Paste Last Transcript"
// puts on the clipboard is the one a dictation with the same end and
// values leaves there: with that end's "Append" text, its escapes
// resolved, without its key presses (user, 2026-11-16, for dictations
// and "Copy Last Transcript").

/// The profile of the application in front doesn't paste, and the end
/// the text takes in it appends `append`.
fn app_that_does_not_paste(append: &str) -> ForInsert {
    let mut insert = app_profile(PasteMethod::None, None);
    insert.end.append_text = append.to_string();
    insert
}

/// The end shortcut the last dictation ended with, appending `append`.
fn ended_with(append: &str) -> EndKey {
    EndKey {
        id: "mfg".to_string(),
        append_text: append.to_string(),
        ..Default::default()
    }
}

#[test]
fn paste_last_puts_the_app_in_front_s_append_text_resolved_on_the_clipboard() {
    for (append, expected) in [
        (APP_APPEND, "Hallo [app]"),
        (r"\n\tMfG", "Hallo\n\tMfG"),
        ("", "Hallo"),
    ] {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
        ports.app_in_front = Some(app_that_does_not_paste(append));
        assert_eq!(
            paste_last_with(&ports),
            PasteLastOutcome::OnClipboard,
            "{append}"
        );
        assert_eq!(
            ports.did(),
            vec![Did::OnClipboard {
                text: expected.to_string(),
                notice_ms: Some(APP_NOTICE_MS),
            }],
            "{append}"
        );
    }
}

#[test]
fn paste_last_puts_the_append_text_of_the_end_the_dictation_ended_with_on_the_clipboard() {
    // Without profiles by application: the end it ended with, not the
    // one a text takes that no end chose.
    let mut ports = FakePasteLast::in_use(PasteMethod::None);
    ports.settings.end_keys = crate::end_keys::builtin(r"\s[XYZ]", false);
    ports.ended_with = Some(ended_with(r"\nMfG"));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo\nMfG".to_string(),
            notice_ms: Some(2500),
        }]
    );
}

#[test]
fn paste_last_puts_the_append_text_of_the_end_no_end_chose_on_the_clipboard() {
    // DanyWhere doesn't know how the last dictation ended: the end a
    // text takes that no end chose (`end_keys::fallback_end`).
    let mut ports = FakePasteLast::in_use(PasteMethod::None);
    ports.settings.end_keys = crate::end_keys::builtin(r"\s[XYZ]", false);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo [XYZ]".to_string(),
            notice_ms: Some(2500),
        }]
    );
}

#[test]
fn paste_last_puts_no_key_press_on_the_clipboard() {
    // A key press has nowhere to go on the clipboard: only the text.
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.app_in_front = Some(app_that_does_not_paste(r"\s{Enter}"));
    paste_last_with(&ports);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo ".to_string(),
            notice_ms: Some(APP_NOTICE_MS),
        }]
    );

    let mut ports = FakePasteLast::in_use(PasteMethod::None);
    ports.ended_with = Some(ended_with("{Enter}"));
    paste_last_with(&ports);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo".to_string(),
            notice_ms: Some(2500),
        }]
    );
}

#[test]
fn without_accessibility_paste_last_puts_the_append_text_of_the_end_it_ended_with_on_the_clipboard()
{
    // The application in front isn't looked at (C3), so its end doesn't
    // count; with Accessibility the paste is as before: the text, then
    // the "Append" text after it.
    for (skipped, trusted) in STATES {
        let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::CtrlV);
        ports.settings = with_choice(ports.settings, skipped);
        ports.ended_with = Some(ended_with(r"\nMfG{Enter}"));
        let state = format!("skipped {skipped}, trusted {trusted}");
        with_system_trusted(trusted, || paste_last_with(&ports));
        let expected = if skipped {
            Did::OnClipboard {
                text: "Hallo\nMfG".to_string(),
                notice_ms: Some(2500),
            }
        } else {
            Did::Pasted {
                text: "Hallo".to_string(),
                method: PasteMethod::CtrlV,
                append: APP_APPEND.to_string(),
            }
        };
        assert_eq!(ports.did(), vec![expected], "{state}");
    }
}

#[test]
fn paste_last_during_a_recording_puts_the_append_text_on_the_clipboard_too() {
    // Quietly, as before: no sound, no notice.
    let ports = FakePasteLast::in_use(PasteMethod::CtrlV).app_in_front(PasteMethod::None);
    ports.dictating.set(true);
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::OnClipboard);
    assert_eq!(
        ports.did(),
        vec![Did::OnClipboard {
            text: "Hallo [app]".to_string(),
            notice_ms: None,
        }]
    );
    assert_eq!(ports.sounds.get(), 0);
}

#[test]
fn paste_last_still_pastes_the_text_and_sends_the_append_text_after_it() {
    // Pasting is unchanged: the "Append" text goes to the paste, not
    // into the text.
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV);
    ports.ended_with = Some(ended_with(r"\s{Enter}"));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![Did::Pasted {
            text: "Hallo".to_string(),
            method: PasteMethod::CtrlV,
            append: r"\s{Enter}".to_string(),
        }]
    );
}

// -----------------------------------------------------------------------
// DanyWhere's input method (user's decision, 2026-11-23): the rule
// -----------------------------------------------------------------------

const METHODS: [PasteMethod; 6] = [
    PasteMethod::None,
    PasteMethod::ExternalScript,
    PasteMethod::CtrlV,
    PasteMethod::Direct,
    PasteMethod::CtrlShiftV,
    PasteMethod::ShiftInsert,
];

/// The rule as decided (PROTOCOL.md "The rule", the plan of 2026-11-23),
/// written out apart from the code: `skipped` is the choice to go
/// without Accessibility.
fn ruled(
    method: PasteMethod,
    skipped: bool,
    clipboard: ClipboardHandling,
    context: InsertionContext,
) -> Insertion {
    let sends_keys = matches!(
        method,
        PasteMethod::CtrlV
            | PasteMethod::Direct
            | PasteMethod::CtrlShiftV
            | PasteMethod::ShiftInsert
    );
    let copies = clipboard == ClipboardHandling::CopyToClipboard;
    if context.copy_requested {
        return Insertion::CopyInstead;
    }
    // 1. A waiting service call keeps the text; else an added source
    //    inserts what would be pasted with keys, with or without
    //    Accessibility; the key presses and the copy only with it.
    //    Without Accessibility "None" is the mode's own paste method,
    //    not pasting turned off.
    let through_input_method = sends_keys || (method == PasteMethod::None && skipped);
    if context.input_method_added && through_input_method && !context.call_waiting {
        return Insertion::InputMethod {
            then_keys: !skipped,
            then_copy: !skipped && copies,
        };
    }
    // 2. and 3. As before the input method.
    if method == PasteMethod::ExternalScript || (sends_keys && !skipped) {
        Insertion::Paste
    } else if skipped && context.service_available {
        Insertion::WaitForService
    } else if copies {
        Insertion::LeaveOnClipboard
    } else {
        Insertion::HistoryOnly
    }
}

/// Every context: service, source added, call waiting, copy asked.
fn contexts() -> Vec<InsertionContext> {
    let mut all = Vec::new();
    for service_available in [true, false] {
        for input_method_added in [false, true] {
            for call_waiting in [false, true] {
                for copy_requested in [false, true] {
                    all.push(InsertionContext {
                        service_available,
                        input_method_added,
                        call_waiting,
                        copy_requested,
                    });
                }
            }
        }
    }
    all
}

#[test]
fn the_rule_decides_every_combination_as_decided() {
    let mut differ = Vec::new();
    let mut cases = 0;
    for method in METHODS {
        for (skipped, trusted) in STATES {
            for clipboard in [
                ClipboardHandling::DontModify,
                ClipboardHandling::CopyToClipboard,
            ] {
                for context in contexts() {
                    cases += 1;
                    let mut settings = with_choice(get_default_settings(), skipped);
                    settings.paste_method = method;
                    settings.clipboard_handling = clipboard;
                    let got = with_system_trusted(trusted, || insertion(&settings, context));
                    let expected = ruled(method, skipped, clipboard, context);
                    if got != expected {
                        differ.push(format!(
                            "{method:?}, skipped {skipped}, trusted {trusted}, {clipboard:?}, {context:?}: {got:?}, expected {expected:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {cases} cases differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

#[test]
fn a_text_goes_through_the_input_method_only_with_a_method_that_sends_keys() {
    for method in METHODS {
        let mut settings = get_default_settings();
        settings.paste_method = method;
        assert!(
            !inserts_through_input_method(&settings, false),
            "{method:?}, not added"
        );
        assert_eq!(
            inserts_through_input_method(&settings, true),
            crate::insertion::sends_keys(method),
            "{method:?}, added"
        );
    }
}

#[test]
fn without_accessibility_the_mode_s_own_settings_insert_through_an_added_source() {
    // As "Continue without Accessibility" leaves them: paste method
    // "None", set by the mode, not chosen by the user. Every Mac without
    // Accessibility has it (found in the first real run, 2026-11-24).
    let settings = settings_without_accessibility();
    assert_eq!(settings.paste_method, PasteMethod::None);
    let added = InsertionContext {
        service_available: true,
        input_method_added: true,
        ..InsertionContext::default()
    };
    assert!(inserts_through_input_method(&settings, true));
    assert_eq!(
        insertion(&settings, added),
        Insertion::InputMethod {
            then_keys: false,
            then_copy: false
        }
    );
    assert_eq!(
        dictation_target_with(&settings, added),
        DictationTarget::Pasted
    );
    // Not added: it waits for the service, as before.
    assert_eq!(
        insertion(&settings, added.without_input_method()),
        Insertion::WaitForService
    );
    // A waiting service call still gets it.
    let called = InsertionContext {
        call_waiting: true,
        ..added
    };
    assert_eq!(insertion(&settings, called), Insertion::WaitForService);
    // With Accessibility, "None" is pasting turned off, and it stays off.
    let off = with_choice(settings.clone(), false);
    assert!(!inserts_through_input_method(&off, true));
    assert!(!matches!(
        insertion(&off, added),
        Insertion::InputMethod { .. }
    ));
}

#[test]
fn an_insertion_that_fails_falls_back_as_without_the_input_method() {
    let added = InsertionContext {
        service_available: true,
        input_method_added: true,
        ..InsertionContext::default()
    };
    // With Accessibility: pasted as today.
    let mut with = get_default_settings();
    with.paste_method = PasteMethod::CtrlV;
    assert!(matches!(
        insertion(&with, added),
        Insertion::InputMethod { .. }
    ));
    assert_eq!(
        insertion(&with, added.without_input_method()),
        Insertion::Paste
    );
    // Without: it waits for the service as today.
    let mut without = settings_without_accessibility();
    without.paste_method = PasteMethod::CtrlV;
    assert!(matches!(
        insertion(&without, added),
        Insertion::InputMethod { .. }
    ));
    assert_eq!(
        insertion(&without, added.without_input_method()),
        Insertion::WaitForService
    );
}

#[test]
fn without_accessibility_a_text_through_the_input_method_goes_into_the_app_in_front() {
    let mut settings = settings_without_accessibility();
    settings.paste_method = PasteMethod::CtrlV;
    let added = InsertionContext {
        service_available: true,
        input_method_added: true,
        ..InsertionContext::default()
    };
    assert_eq!(
        dictation_target_with(&settings, added),
        DictationTarget::Pasted
    );
    // So the profile of the application in front may redo it.
    assert!(goes_into_app_in_front(&settings, added));
    // Not added: it waits, as before.
    let not_added = added.without_input_method();
    assert_eq!(
        dictation_target_with(&settings, not_added),
        DictationTarget::InsertService
    );
    assert!(!goes_into_app_in_front(&settings, not_added));
    // A waiting service call inserts it there itself.
    let called = InsertionContext {
        call_waiting: true,
        ..added
    };
    assert_eq!(
        dictation_target_with(&settings, called),
        DictationTarget::InsertService
    );
    assert!(goes_into_app_in_front(&settings, called));
    // "Copy Last Transcript" puts it on the clipboard instead.
    let copied = InsertionContext {
        copy_requested: true,
        ..added
    };
    assert_eq!(
        dictation_target_with(&settings, copied),
        DictationTarget::InsertService
    );
    // "None", as the mode itself sets it: through the input method too.
    settings.paste_method = PasteMethod::None;
    assert_eq!(
        dictation_target_with(&settings, added),
        DictationTarget::Pasted
    );
    assert!(goes_into_app_in_front(&settings, added));
    // An external script pastes by its own means; nothing goes through
    // the input method.
    settings.paste_method = PasteMethod::ExternalScript;
    assert!(!inserts_through_input_method(&settings, true));
}

#[test]
fn a_dictation_the_input_method_inserted_waits_for_nothing() {
    let end = DictationEnd {
        inserted_by_input_method: true,
        ..delivered()
    };
    for settings in [get_default_settings(), settings_without_accessibility()] {
        // No waiting sound with the done sound off; the done sound on.
        assert_eq!(
            sound_after_dictation(&with_sounds(settings.clone(), false), true, end),
            None
        );
        assert_eq!(
            sound_after_dictation(&with_sounds(settings, true), true, end),
            Some(SoundType::Done)
        );
    }
    // And the overlay just hides.
    assert_eq!(
        overlay_after(DictationTarget::Pasted, &settings_without_accessibility()),
        None
    );
    assert_eq!(
        overlay_after(
            DictationTarget::InsertService,
            &settings_without_accessibility()
        ),
        Some((DictationNotice::ReadyToInsert, Duration::from_millis(2500)))
    );
}

// ---- Selecting the source around a dictation --------------------------

/// A fake input method, added or not, and the calls it got.
fn fake_input_method(added: bool) -> (Arc<FakeInputMethod>, Arc<Mutex<Vec<ImCall>>>) {
    let calls = Arc::default();
    (
        Arc::new(FakeInputMethod::keeping_calls_in(added, inserted(), &calls)),
        calls,
    )
}

#[test]
fn a_recording_selects_the_source_only_when_its_text_goes_through_it() {
    for method in METHODS {
        for (skipped, trusted) in STATES {
            for added in [false, true] {
                let mut settings = with_choice(get_default_settings(), skipped);
                settings.paste_method = method;
                let (input_method, calls) = fake_input_method(added);
                let input_method: Arc<dyn InputMethod> = input_method;
                let hold =
                    with_system_trusted(trusted, || begin_input_source(&settings, &input_method));
                let case =
                    format!("{method:?}, skipped {skipped}, trusted {trusted}, added {added}");
                // Without Accessibility "None" is the mode's own paste
                // method, not pasting turned off.
                let goes_through = added
                    && (crate::insertion::sends_keys(method)
                        || (method == PasteMethod::None && skipped));
                assert_eq!(hold.is_some(), goes_through, "{case}");
                let begun = if goes_through {
                    vec![ImCall::Begin]
                } else {
                    Vec::new()
                };
                assert_eq!(*calls.lock().unwrap(), begun, "{case}");
                // Its end comes with the hold, once.
                drop(hold);
                let ended = if goes_through {
                    vec![ImCall::Begin, ImCall::End]
                } else {
                    Vec::new()
                };
                assert_eq!(*calls.lock().unwrap(), ended, "{case}");
            }
        }
    }
}

#[test]
fn a_hold_ends_whatever_the_source_answers_by_then() {
    // The main thread didn't answer in time, so the source seems not
    // added: the hold that began ends all the same, or DanyWhere's
    // source would stay selected.
    let (input_method, calls) = fake_input_method(true);
    let hold = InputSourceHold::begin(input_method.clone());
    input_method.set_added(false);
    drop(hold);
    assert_eq!(*calls.lock().unwrap(), vec![ImCall::Begin, ImCall::End]);
}

// ---- "Paste Last Transcript" through the input method -----------------

impl FakePasteLast {
    /// The user has added DanyWhere's input source; inserting through
    /// it gives `insert`.
    fn with_input_method(mut self, insert: Result<Inserted, InsertFailure>) -> Self {
        self.input_method_added = true;
        self.input_method_insert = insert;
        self
    }
}

fn im(call: ImCall) -> Did {
    Did::InputMethod(call)
}

fn insert(text: &str) -> Did {
    im(ImCall::Insert(text.to_string()))
}

/// "Paste Last" holds the source before it inserts, as every operation
/// does; the hold ends after its last attempt.
fn begun() -> Did {
    im(ImCall::Begin)
}

#[test]
fn paste_last_inserts_through_the_input_method_once_its_source_is_added() {
    // With its "Append" text, without the clipboard; then the source
    // from before again.
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(inserted());
    ports.ended_with = Some(ended_with(r"\nMfG"));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![begun(), insert("Hallo\nMfG"), im(ImCall::End)]
    );
    assert_eq!(ports.sounds.get(), 0);
}

#[test]
fn paste_last_through_the_input_method_sends_the_append_keys_after_it() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(inserted());
    ports.ended_with = Some(ended_with(r"\s{Enter}"));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![
            begun(),
            Did::KeyWindow,
            insert("Hallo "),
            Did::Keys(vec![AppendKey::Enter]),
            im(ImCall::End)
        ],
        "the place the keys go to is taken before the text goes in"
    );
}

#[test]
fn paste_last_inserts_nothing_more_when_the_input_method_may_have_inserted_it() {
    // Sent, but not confirmed in time: a ⌘V could put it in twice, and
    // an Enter could send what isn't there.
    let mut ports =
        FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(Err(InsertFailure::Unanswered));
    ports.ended_with = Some(ended_with(r"\s{Enter}"));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![begun(), Did::KeyWindow, insert("Hallo "), im(ImCall::End)],
        "the place, asked before the text, goes unused"
    );
}

#[test]
fn paste_last_through_the_input_method_copies_only_when_set_so() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(inserted());
    ports.settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
    ports.ended_with = Some(ended_with(r"\s"));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    // Quietly, as a paste copies.
    assert_eq!(
        ports.did(),
        vec![
            begun(),
            insert("Hallo "),
            Did::OnClipboard {
                text: "Hallo ".to_string(),
                notice_ms: None,
            },
            im(ImCall::End)
        ]
    );
    assert_eq!(ports.sounds.get(), 0);
}

#[test]
fn paste_last_pastes_as_before_when_the_input_method_cannot_insert() {
    for failure in [
        InsertFailure::NoClient,
        InsertFailure::NotConnected,
        InsertFailure::Failed("timeout".to_string()),
    ] {
        let mut ports =
            FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(Err(failure.clone()));
        ports.ended_with = Some(ended_with(r"\s{Enter}"));
        assert_eq!(
            paste_last_with(&ports),
            PasteLastOutcome::Pasted,
            "{failure:?}"
        );
        assert_eq!(
            ports.did(),
            vec![
                begun(),
                // Asked before the text; the paste takes its own.
                Did::KeyWindow,
                insert("Hallo "),
                Did::Pasted {
                    text: "Hallo".to_string(),
                    method: PasteMethod::CtrlV,
                    append: r"\s{Enter}".to_string(),
                },
                im(ImCall::End)
            ],
            "{failure:?}"
        );
    }
}

#[test]
fn paste_last_inserts_through_the_input_method_with_the_app_in_front_s_profile() {
    let mut ports = FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(inserted());
    ports.app_in_front = Some(app_profile(PasteMethod::CtrlShiftV, Some("Redone")));
    assert_eq!(paste_last_with(&ports), PasteLastOutcome::Pasted);
    assert_eq!(
        ports.did(),
        vec![begun(), insert("Redone [app]"), im(ImCall::End)]
    );
}

#[test]
fn paste_last_leaves_the_input_method_alone_where_nothing_is_pasted_with_keys() {
    // Pasting off, an external script, or no Accessibility: as before,
    // and the input source isn't touched.
    let off = FakePasteLast::in_use(PasteMethod::None).with_input_method(inserted());
    assert_eq!(paste_last_with(&off), PasteLastOutcome::OnClipboard);
    assert_eq!(
        off.did(),
        vec![Did::OnClipboard {
            text: "Hallo".to_string(),
            notice_ms: Some(2500),
        }]
    );
    let script = FakePasteLast::in_use(PasteMethod::ExternalScript).with_input_method(inserted());
    assert_eq!(paste_last_with(&script), PasteLastOutcome::Pasted);
    assert!(matches!(
        script.did().as_slice(),
        [Did::Pasted {
            method: PasteMethod::ExternalScript,
            ..
        }]
    ));
    for trusted in [true, false] {
        let mut without = FakePasteLast::in_use(PasteMethod::CtrlV).with_input_method(inserted());
        without.settings = with_choice(without.settings, true);
        let outcome = with_system_trusted(trusted, || paste_last_with(&without));
        assert_eq!(outcome, PasteLastOutcome::OnClipboard, "trusted {trusted}");
        assert!(
            !without
                .did()
                .iter()
                .any(|did| matches!(did, Did::InputMethod(_))),
            "trusted {trusted}: {:?}",
            without.did()
        );
    }
}
