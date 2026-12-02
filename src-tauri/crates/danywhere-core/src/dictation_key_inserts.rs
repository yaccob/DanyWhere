//! DanyWhere: without Accessibility, the dictation shortcut's second press
//! ends the dictation and inserts it as soon as it's ready, as it does with
//! Accessibility (user, 2026-11-12).
//!
//! macOS lets an app ask DanyWhere for text only when a key press reaches
//! that app and calls a service there (`insert_service`). So while a locked
//! recording runs (toggle, or hold-or-toggle after a tap), DanyWhere releases
//! its dictation shortcuts (plain, with post-processing): their
//! next press reaches the app being typed in, where it is the key equivalent
//! of that shortcut's "end dictation" service, which ends the recording and
//! answers with the text. As soon as the recording ends, for whatever reason,
//! DanyWhere takes the shortcuts back.
//!
//! Push-to-talk can't work this way: a key release calls no service.
//!
//! Where no service can take the press (the Finder, no text field), "Copy
//! Last Transcript" ends the recording and puts the text on the clipboard
//! once it's ready. "Paste Last Transcript" is the "Insert Last Dictation"
//! service's own shortcut then (`insert_service`), so during a recording
//! it ends and inserts like the second press.
//!
//! An app that was already open when DanyWhere gave the services their
//! shortcuts learns them only after a restart (2026-11-11/12; the user's
//! iTerm2 on the company Mac, 2026-11-13). In such an app DanyWhere keeps
//! its shortcuts: the next press ends the dictation through DanyWhere, the
//! text goes on the clipboard, and a notice names the app to restart. A
//! shortcut that can't be a service's key equivalent at all (⌥ without ⌘ or
//! ⌃, which types a character) is never released either.

use crate::settings::ShortcutBinding;
use crate::tray_state::TrayIconState;

/// The dictation shortcuts to release and take back: the keys the two "end
/// dictation" services stand for (`services`, from
/// `insert_service::service_bindings`: the first start shortcut and the
/// first hold shortcut with a combination of its own, as registered, so one that isn't
/// registered is left alone: taking it back would register it), each once.
/// A shortcut that can't be its service's key equivalent stays DanyWhere's:
/// released, its press would reach no service (⌥Space on the company Mac,
/// 2026-11-13). DanyWhere, 2026-11-26: only so far that it ends as before;
/// the mode without Accessibility is parked. `can_call_a_service` says
/// whether a combination can be a service's key equivalent (in the app
/// `app_dictation_keys::can_call_a_service`, from `insert_service`).
pub fn bindings_to_release(
    services: &[ShortcutBinding],
    can_call_a_service: impl Fn(&str) -> bool,
) -> Vec<ShortcutBinding> {
    let mut released: Vec<ShortcutBinding> = Vec::new();
    for binding in services {
        let can_insert = can_call_a_service(&binding.current_binding);
        if can_insert && !released.iter().any(|other| other.id == binding.id) {
            released.push(binding.clone());
        }
    }
    released
}

/// The app in front while a locked recording runs.
#[derive(Debug, Clone, PartialEq)]
pub struct FrontApp {
    pub pid: i32,
    pub name: String,
    /// When it was launched, in seconds since the Unix epoch, if macOS knows.
    pub launched_at: Option<f64>,
}

/// An app launched this soon after DanyWhere wrote the services' shortcuts
/// may still have read the old ones: `pbs -update` reloads them in the
/// background.
pub const SERVICES_RELOAD_MARGIN_SECS: f64 = 5.0;

/// Whether `app` was already running when DanyWhere last gave the "end
/// dictation" services their shortcuts (`written_at`, seconds since the Unix
/// epoch), so it knows them only after a restart. An unknown time, and
/// DanyWhere itself (`own_pid`), count as knowing them, as before.
pub fn missed_the_shortcuts(app: &FrontApp, written_at: Option<u64>, own_pid: i32) -> bool {
    if app.pid == own_pid {
        return false;
    }
    match (app.launched_at, written_at) {
        (Some(launched_at), Some(written_at)) => {
            launched_at < written_at as f64 + SERVICES_RELOAD_MARGIN_SECS
        }
        _ => false,
    }
}

/// What the dictation shortcuts' next press does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecondPress {
    /// DanyWhere keeps its shortcuts: no locked recording, Accessibility, or
    /// the setting is off.
    Keep,
    /// Released: the press reaches the app, where it calls the service that
    /// ends the dictation and inserts it.
    Release,
    /// Kept during a locked recording because the app in front doesn't know
    /// the services' shortcuts yet: the press ends the dictation through
    /// DanyWhere, and the text goes on the clipboard with a notice naming
    /// `app`.
    KeepAndCopy { app: String },
}

/// Decides [`SecondPress`]: `release_wanted` is [`releases_dictation_keys`],
/// `front` the app in front, `written_at` and `own_pid` as in
/// [`missed_the_shortcuts`].
pub fn second_press(
    release_wanted: bool,
    front: Option<&FrontApp>,
    written_at: Option<u64>,
    own_pid: i32,
) -> SecondPress {
    if !release_wanted {
        return SecondPress::Keep;
    }
    match front {
        Some(app) if missed_the_shortcuts(app, written_at, own_pid) => SecondPress::KeepAndCopy {
            app: app.name.clone(),
        },
        _ => SecondPress::Release,
    }
}

/// Whether DanyWhere releases its dictation shortcuts now. `waits_for_service`
/// is whether finished dictations wait for the "Insert Last Dictation"
/// service (macOS without Accessibility), `enabled` the setting "Dictation
/// shortcut also inserts", `recording_locked` whether a recording runs that
/// only the next press ends.
pub fn releases_dictation_keys(
    waits_for_service: bool,
    enabled: bool,
    recording_locked: bool,
) -> bool {
    waits_for_service && enabled && recording_locked
}

/// What "Copy Last Transcript" does (user, 2026-11-14: the same with
/// Accessibility and without).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyLastPlan {
    /// Put the last dictation on the clipboard now.
    CopyNow,
    /// End the running recording; its text goes on the clipboard once
    /// ready, instead of being pasted or waiting for a service.
    EndAndPutOnClipboard,
    /// The dictation is being transcribed: its text goes on the clipboard
    /// once ready.
    PutOnClipboardWhenReady,
}

/// Decides what "Copy Last Transcript" does in this phase of a dictation.
pub fn copy_last_plan(phase: TrayIconState) -> CopyLastPlan {
    match phase {
        TrayIconState::Recording => CopyLastPlan::EndAndPutOnClipboard,
        TrayIconState::Transcribing => CopyLastPlan::PutOnClipboardWhenReady,
        TrayIconState::Idle => CopyLastPlan::CopyNow,
    }
}

/// What "Paste Last Transcript" does when DanyWhere receives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteLastPlan {
    /// Paste the last dictation (or leave it on the clipboard where pasting
    /// is off), as always.
    Deliver,
    /// Without Accessibility, where its combination can't be the service's
    /// shortcut (`insert_service::paste_last_is_service_shortcut`): as
    /// before, it does what "Copy Last Transcript" does.
    Copy,
}

/// Decides what "Paste Last Transcript" does; `waits_for_service` is whether
/// dictations wait for the "Insert Last Dictation" service.
pub fn paste_last_plan(waits_for_service: bool) -> PasteLastPlan {
    if waits_for_service {
        PasteLastPlan::Copy
    } else {
        PasteLastPlan::Deliver
    }
}

/// Why a dictation's text goes on the clipboard instead of being pasted or
/// waiting for a service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardReason {
    /// "Copy Last Transcript" asked for it during the dictation.
    CopyLast,
    /// The app in front didn't know the dictation shortcut
    /// ([`SecondPress::KeepAndCopy`]).
    AppMissedShortcut { app: String },
    /// DanyWhere: the selection that went along as context may still be
    /// selected in the application in front and couldn't be collapsed, so
    /// the text didn't replace it (`text_selection::may_insert`).
    SelectionKept,
}

/// The text of the dictation recorded in this session
/// (`dictation_state::RecordingSessions`) is to go on the clipboard. Keyed by
/// session, so a request whose dictation ended without text never takes a
/// later dictation's text.
#[derive(Debug, Default)]
pub struct ClipboardRequest {
    request: std::sync::Mutex<Option<(u64, ClipboardReason)>>,
}

impl ClipboardRequest {
    pub const fn new() -> Self {
        Self {
            request: std::sync::Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(u64, ClipboardReason)>> {
        self.request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// "Copy Last Transcript" asks for the dictation of `session`.
    pub fn request(&self, session: u64) {
        *self.lock() = Some((session, ClipboardReason::CopyLast));
    }

    /// The app in front of the dictation of `session` doesn't know the
    /// shortcut. Leaves a "Copy Last Transcript" request of the same
    /// dictation as it is.
    pub fn request_for_missed_shortcut(&self, session: u64, app: String) {
        let mut requested = self.lock();
        if *requested != Some((session, ClipboardReason::CopyLast)) {
            *requested = Some((session, ClipboardReason::AppMissedShortcut { app }));
        }
    }

    /// An app that knows the shortcut came to the front: its service will
    /// insert the text, so a request made for an earlier app is withdrawn.
    /// A "Copy Last Transcript" request stays.
    pub fn withdraw_missed_shortcut(&self, session: u64) {
        let mut requested = self.lock();
        if matches!(
            &*requested,
            Some((requested_session, ClipboardReason::AppMissedShortcut { .. }))
                if *requested_session == session
        ) {
            *requested = None;
        }
    }

    /// Whether "Copy Last Transcript" asked for the dictation of `session`,
    /// which then is not pasted; the request stays for [`Self::take`].
    pub fn copy_requested(&self, session: u64) -> bool {
        matches!(
            &*self.lock(),
            Some((requested_session, ClipboardReason::CopyLast)) if *requested_session == session
        )
    }

    /// Why the dictation of `session` goes on the clipboard, if it does; the
    /// request is used up then.
    pub fn take(&self, session: u64) -> Option<ClipboardReason> {
        let mut requested = self.lock();
        match requested.take() {
            Some((requested_session, reason)) if requested_session == session => Some(reason),
            other => {
                *requested = other;
                None
            }
        }
    }
}

/// Whether finished dictations wait for the "Insert Last Dictation" service
/// (macOS without Accessibility), the precondition for all of this.
pub fn waits_for_service(settings: &crate::settings::AppSettings) -> bool {
    waits_for_service_on(settings, crate::delivery::INSERT_SERVICE_AVAILABLE)
}

/// [`waits_for_service`] where the build offers the service if
/// `service_available`.
fn waits_for_service_on(settings: &crate::settings::AppSettings, service_available: bool) -> bool {
    crate::delivery::dictation_target(settings, service_available)
        == crate::delivery::DictationTarget::InsertService
}

// ---------------------------------------------------------------------------
// How an end shortcut's text gets in, for the end shortcuts' list
// ---------------------------------------------------------------------------

/// How the text of a dictation that ends with an end shortcut gets into the
/// app in front on macOS without Accessibility (sidecar note
/// `qa/2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen.md`,
/// "Offen", question 3; user's go 2026-12-01): the list says it under each
/// end shortcut, since one with a released dictation shortcut's combination
/// takes another way than the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum EndKeyInsertion {
    /// Its combination is a dictation shortcut DanyWhere releases during a
    /// locked recording ([`bindings_to_release`]): its press calls the "end
    /// dictation" service in the app, which inserts the answer itself. No
    /// key press follows it, a selection in the field is replaced, and the
    /// app waits for the text.
    Service,
    /// DanyWhere inserts it through its input source.
    InputSource,
    /// It waits for "Insert Last Dictation", the shortcut of "Paste Last
    /// Transcript".
    WaitsForInsertLast,
    /// Any other way the settings give (on the clipboard, only in History).
    Other,
}

/// One end shortcut's [`EndKeyInsertion`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct EndKeyInsertionOf {
    /// The end shortcut's id.
    pub id: String,
    pub insertion: EndKeyInsertion,
}

/// How each end shortcut of `values` (a scope's: the defaults, a profile or
/// the values in use) inserts with the app's `settings`, `service_available`
/// ([`crate::delivery::INSERT_SERVICE_AVAILABLE`]) and DanyWhere's input
/// source added or not. Empty unless finished dictations wait for the
/// service (macOS without Accessibility), where every end inserts as before.
/// `can_call_a_service` as for [`bindings_to_release`].
pub fn end_key_insertions(
    settings: &crate::settings::AppSettings,
    values: &crate::profiles::ProfileValues,
    service_available: bool,
    input_method_added: bool,
    can_call_a_service: impl Fn(&str) -> bool,
) -> Vec<EndKeyInsertionOf> {
    let settings = crate::app_profiles::with_values(settings, Some(values));
    if !waits_for_service_on(&settings, service_available) {
        return Vec::new();
    }
    // What a locked recording releases, by the same rule as `decide` and
    // `reconcile_release`, for this scope's start and hold shortcuts.
    let released = if releases_dictation_keys(true, settings.dictation_key_inserts, true) {
        let services: Vec<ShortcutBinding> = [false, true]
            .into_iter()
            .filter_map(|post_process| crate::start_keys::service_binding(values, post_process))
            .collect();
        bindings_to_release(&services, can_call_a_service)
    } else {
        Vec::new()
    };
    let otherwise = match crate::delivery::insertion(
        &settings,
        crate::delivery::InsertionContext {
            service_available,
            input_method_added,
            ..Default::default()
        },
    ) {
        crate::delivery::Insertion::InputMethod { .. } => EndKeyInsertion::InputSource,
        crate::delivery::Insertion::WaitForService => EndKeyInsertion::WaitsForInsertLast,
        _ => EndKeyInsertion::Other,
    };
    values
        .end_keys
        .iter()
        .map(|end| EndKeyInsertionOf {
            id: end.id.clone(),
            insertion: if released.iter().any(|binding| {
                crate::key_sides::identical_press(&binding.current_binding, &end.shortcut)
            }) {
                EndKeyInsertion::Service
            } else {
                otherwise
            },
        })
        .collect()
}

/// The values a settings page shows: `scope`'s, or without one the values in
/// use.
pub fn values_of_scope(
    settings: &crate::settings::AppSettings,
    scope: Option<&crate::profile_layers::Scope>,
) -> crate::profiles::ProfileValues {
    match scope {
        Some(crate::profile_layers::Scope::Defaults) => crate::profiles::default_values(settings),
        Some(crate::profile_layers::Scope::Profile { id }) => {
            crate::profiles::values_of(settings, id)
                .unwrap_or_else(|| crate::profiles::ProfileValues::from_settings(settings))
        }
        None => crate::profiles::ProfileValues::from_settings(settings),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn bindings(pairs: &[(&str, &str)]) -> HashMap<String, ShortcutBinding> {
        pairs
            .iter()
            .map(|(id, keys)| {
                (
                    id.to_string(),
                    ShortcutBinding {
                        id: id.to_string(),
                        name: String::new(),
                        description: String::new(),
                        default_binding: keys.to_string(),
                        current_binding: keys.to_string(),
                    },
                )
            })
            .collect()
    }

    /// The service bindings of `pairs`, in order.
    fn services(pairs: &[(&str, &str)]) -> Vec<ShortcutBinding> {
        let all = bindings(pairs);
        pairs.iter().map(|(id, _)| all[*id].clone()).collect()
    }

    fn ids(bindings: &[ShortcutBinding]) -> Vec<&str> {
        bindings.iter().map(|b| b.id.as_str()).collect()
    }

    /// The app's check in short (`app_dictation_keys::can_call_a_service`):
    /// ⌥ without ⌘ or ⌃ types a character and calls no service.
    fn can_call_a_service(keys: &str) -> bool {
        !keys.starts_with("option+")
    }

    const OWN_PID: i32 = 4242;
    /// When the services got their shortcuts in these tests.
    const WRITTEN_AT: u64 = 1_763_000_000;

    fn app_launched_at(launched_at: Option<f64>) -> FrontApp {
        FrontApp {
            pid: 77,
            name: "iTerm2".to_string(),
            launched_at,
        }
    }

    #[test]
    fn an_app_launched_before_the_shortcuts_were_written_missed_them() {
        let app = app_launched_at(Some(WRITTEN_AT as f64 - 3600.0));
        assert!(missed_the_shortcuts(&app, Some(WRITTEN_AT), OWN_PID));
    }

    #[test]
    fn an_app_launched_while_the_services_reloaded_counts_as_missing_them() {
        let app = app_launched_at(Some(WRITTEN_AT as f64 + 1.0));
        assert!(missed_the_shortcuts(&app, Some(WRITTEN_AT), OWN_PID));
    }

    #[test]
    fn an_app_launched_after_the_shortcuts_were_written_knows_them() {
        let app = app_launched_at(Some(WRITTEN_AT as f64 + SERVICES_RELOAD_MARGIN_SECS + 1.0));
        assert!(!missed_the_shortcuts(&app, Some(WRITTEN_AT), OWN_PID));
    }

    #[test]
    fn unknown_times_and_danywhere_itself_count_as_knowing_the_shortcuts() {
        assert!(!missed_the_shortcuts(
            &app_launched_at(None),
            Some(WRITTEN_AT),
            OWN_PID
        ));
        assert!(!missed_the_shortcuts(
            &app_launched_at(Some(0.0)),
            None,
            OWN_PID
        ));
        let danywhere = FrontApp {
            pid: OWN_PID,
            name: "DanyWhere".to_string(),
            launched_at: Some(0.0),
        };
        assert!(!missed_the_shortcuts(&danywhere, Some(WRITTEN_AT), OWN_PID));
    }

    #[test]
    fn the_second_press_reaches_an_app_that_knows_the_shortcut() {
        let app = app_launched_at(Some(WRITTEN_AT as f64 + 600.0));
        assert_eq!(
            second_press(true, Some(&app), Some(WRITTEN_AT), OWN_PID),
            SecondPress::Release
        );
        // Nothing in front: as before.
        assert_eq!(
            second_press(true, None, Some(WRITTEN_AT), OWN_PID),
            SecondPress::Release
        );
    }

    #[test]
    fn the_second_press_stays_danywheres_in_an_app_that_missed_the_shortcut() {
        let app = app_launched_at(Some(WRITTEN_AT as f64 - 600.0));
        assert_eq!(
            second_press(true, Some(&app), Some(WRITTEN_AT), OWN_PID),
            SecondPress::KeepAndCopy {
                app: "iTerm2".to_string()
            }
        );
    }

    #[test]
    fn the_second_press_stays_danywheres_when_no_release_is_wanted() {
        let app = app_launched_at(Some(WRITTEN_AT as f64 - 600.0));
        assert_eq!(
            second_press(false, Some(&app), Some(WRITTEN_AT), OWN_PID),
            SecondPress::Keep
        );
    }

    #[test]
    fn a_missed_shortcut_puts_the_text_on_the_clipboard_with_the_apps_name() {
        let request = ClipboardRequest::new();
        request.request_for_missed_shortcut(5, "iTerm2".to_string());
        assert_eq!(
            request.take(5),
            Some(ClipboardReason::AppMissedShortcut {
                app: "iTerm2".to_string()
            })
        );
        assert_eq!(request.take(5), None, "used up");
    }

    #[test]
    fn switching_to_an_app_that_knows_the_shortcut_withdraws_the_request() {
        let request = ClipboardRequest::new();
        request.request_for_missed_shortcut(5, "iTerm2".to_string());
        request.withdraw_missed_shortcut(5);
        assert_eq!(request.take(5), None);
    }

    #[test]
    fn a_copy_last_request_outlives_app_switches() {
        let request = ClipboardRequest::new();
        request.request(5);
        request.withdraw_missed_shortcut(5);
        request.request_for_missed_shortcut(5, "iTerm2".to_string());
        assert_eq!(request.take(5), Some(ClipboardReason::CopyLast));
    }

    #[test]
    fn a_missed_shortcut_request_of_another_dictation_is_left_alone() {
        let request = ClipboardRequest::new();
        request.request_for_missed_shortcut(5, "iTerm2".to_string());
        request.withdraw_missed_shortcut(6);
        assert_eq!(request.take(6), None);
        assert_eq!(
            request.take(5),
            Some(ClipboardReason::AppMissedShortcut {
                app: "iTerm2".to_string()
            })
        );
    }

    // ---- How an end shortcut's text gets in (question 3, 2026-12-01) ----

    use crate::end_keys::EndKey;
    use crate::profiles::ProfileValues;
    use crate::start_keys::StartKey;

    fn key(id: &str, shortcut: &str) -> EndKey {
        EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            ..Default::default()
        }
    }

    /// `settings`' values with ⌃Space to start (or `start`), ⌃Space and
    /// ⌃⇧Space to hold, and the end shortcuts ⌃Space, ⌃↩ and ⌃⇧Space.
    fn scope_values(settings: &crate::settings::AppSettings, start: &str) -> ProfileValues {
        let mut values = ProfileValues::from_settings(settings);
        values.start_keys = vec![StartKey {
            id: "start".to_string(),
            shortcut: start.to_string(),
        }];
        values.hold_keys = vec![
            key("hold", "ctrl+space"),
            key("hold_post", "ctrl+shift+space"),
        ];
        values.end_keys = vec![
            key("end_1795300000001", start),
            key("end_1795300000002", "ctrl+enter"),
            key("end_1795300000003", "ctrl+shift+space"),
        ];
        values
    }

    fn without_accessibility() -> crate::settings::AppSettings {
        let mut settings = crate::accessibility_choice::testing::settings_without_accessibility();
        settings.dictation_key_inserts = true;
        settings
    }

    fn insertions(
        settings: &crate::settings::AppSettings,
        start: &str,
        added: bool,
    ) -> Vec<(String, EndKeyInsertion)> {
        end_key_insertions(
            settings,
            &scope_values(settings, start),
            true,
            added,
            can_call_a_service,
        )
        .into_iter()
        .map(|of| (of.id, of.insertion))
        .collect()
    }

    fn expected(ways: [EndKeyInsertion; 3]) -> Vec<(String, EndKeyInsertion)> {
        [
            "end_1795300000001",
            "end_1795300000002",
            "end_1795300000003",
        ]
        .into_iter()
        .map(str::to_string)
        .zip(ways)
        .collect()
    }

    #[test]
    fn an_end_with_a_released_dictation_shortcuts_keys_inserts_through_the_service() {
        use EndKeyInsertion::*;
        let settings = without_accessibility();
        // The first start shortcut and the hold shortcut the post-processing
        // service stands for are released; the others wait for "Insert Last
        // Dictation", or go through the input source once it is added.
        assert_eq!(
            insertions(&settings, "ctrl+space", false),
            expected([Service, WaitsForInsertLast, Service])
        );
        assert_eq!(
            insertions(&settings, "ctrl+space", true),
            expected([Service, InputSource, Service])
        );
    }

    #[test]
    fn without_the_second_press_inserting_no_end_goes_through_the_service() {
        use EndKeyInsertion::*;
        let mut settings = without_accessibility();
        settings.dictation_key_inserts = false;
        assert_eq!(
            insertions(&settings, "ctrl+space", true),
            expected([InputSource, InputSource, InputSource])
        );
    }

    #[test]
    fn a_start_shortcut_that_cant_call_a_service_isnt_released() {
        use EndKeyInsertion::*;
        // ⌥Space types a character (company Mac, 2026-11-13). The
        // post-processing service then stands for the first hold shortcut
        // with keys of its own, ⌃Space, which no end has.
        assert_eq!(
            insertions(&without_accessibility(), "option+space", false),
            expected([WaitsForInsertLast, WaitsForInsertLast, WaitsForInsertLast])
        );
    }

    #[test]
    fn with_accessibility_or_without_the_service_the_list_says_nothing() {
        let with = crate::settings::get_default_settings();
        assert!(end_key_insertions(
            &with,
            &scope_values(&with, "ctrl+space"),
            true,
            true,
            can_call_a_service
        )
        .is_empty());
        let without = without_accessibility();
        assert!(end_key_insertions(
            &without,
            &scope_values(&without, "ctrl+space"),
            false,
            false,
            can_call_a_service
        )
        .is_empty());
    }

    #[test]
    fn the_list_reads_the_scopes_values() {
        let mut settings = without_accessibility();
        crate::profiles::ensure_profiles(&mut settings);
        let defaults = crate::profiles::default_values(&settings);
        assert_eq!(
            values_of_scope(&settings, Some(&crate::profile_layers::Scope::Defaults)),
            defaults
        );
        assert_eq!(
            values_of_scope(&settings, None),
            ProfileValues::from_settings(&settings)
        );
        // A profile that isn't there: the values in use.
        assert_eq!(
            values_of_scope(
                &settings,
                Some(&crate::profile_layers::Scope::Profile {
                    id: "profile_1795300000009".to_string()
                })
            ),
            ProfileValues::from_settings(&settings)
        );
    }

    #[test]
    fn the_check_decides_which_shortcuts_can_be_released() {
        // A combination its check refuses stays DanyWhere's.
        let bindings = services(&[
            ("start_key:start", "option+space"),
            ("hold_key:hold_post", "ctrl+shift+space"),
        ]);
        assert_eq!(
            ids(&bindings_to_release(&bindings, can_call_a_service)),
            ["hold_key:hold_post"]
        );
        assert!(bindings_to_release(&bindings, |_| false).is_empty());
    }

    #[test]
    fn releases_the_shortcuts_during_a_locked_recording_without_accessibility() {
        assert!(releases_dictation_keys(true, true, true));
    }

    #[test]
    fn keeps_the_shortcuts_otherwise() {
        // With Accessibility the second press is DanyWhere's own again.
        assert!(!releases_dictation_keys(false, true, true));
        // The user switched it off.
        assert!(!releases_dictation_keys(true, false, true));
        // No recording, or one that a key release ends (push-to-talk).
        assert!(!releases_dictation_keys(true, true, false));
    }

    #[test]
    fn copy_last_during_a_recording_ends_it_onto_the_clipboard() {
        assert_eq!(
            copy_last_plan(TrayIconState::Recording),
            CopyLastPlan::EndAndPutOnClipboard
        );
        assert_eq!(
            copy_last_plan(TrayIconState::Transcribing),
            CopyLastPlan::PutOnClipboardWhenReady
        );
    }

    #[test]
    fn copy_last_otherwise_copies_the_last_dictation() {
        assert_eq!(copy_last_plan(TrayIconState::Idle), CopyLastPlan::CopyNow);
    }

    #[test]
    fn paste_last_that_reaches_danywhere_without_accessibility_copies() {
        // Only where its combination can't be the service's shortcut.
        assert_eq!(paste_last_plan(true), PasteLastPlan::Copy);
    }

    #[test]
    fn paste_last_otherwise_delivers_as_before() {
        assert_eq!(paste_last_plan(false), PasteLastPlan::Deliver);
    }

    #[test]
    fn a_copy_request_keeps_its_dictation_from_being_pasted() {
        let request = ClipboardRequest::new();
        assert!(!request.copy_requested(5), "nothing requested");
        request.request(5);
        assert!(request.copy_requested(5));
        assert!(!request.copy_requested(6), "another dictation");
        // Asking doesn't use the request up.
        assert_eq!(request.take(5), Some(ClipboardReason::CopyLast));
        assert!(!request.copy_requested(5), "used up");
    }

    #[test]
    fn a_missed_shortcut_never_keeps_a_dictation_from_being_pasted() {
        // That happens only without Accessibility, where nothing is pasted.
        let request = ClipboardRequest::new();
        request.request_for_missed_shortcut(5, "iTerm2".to_string());
        assert!(!request.copy_requested(5));
    }

    #[test]
    fn a_clipboard_request_is_taken_once_by_its_dictation() {
        let request = ClipboardRequest::new();
        request.request(5);
        assert_eq!(request.take(5), Some(ClipboardReason::CopyLast));
        assert_eq!(request.take(5), None, "used up");
    }

    #[test]
    fn a_clipboard_request_never_takes_another_dictations_text() {
        let request = ClipboardRequest::new();
        assert_eq!(request.take(5), None, "nothing requested");
        request.request(5);
        // An earlier dictation finishing late leaves the request alone.
        assert_eq!(request.take(4), None);
        assert_eq!(request.take(5), Some(ClipboardReason::CopyLast));
        // A request whose dictation ended without text is not used by the next.
        request.request(6);
        assert_eq!(request.take(7), None);
    }

    #[test]
    fn a_binding_both_services_stand_for_is_released_once() {
        let bindings = services(&[
            ("start_key:start", "ctrl+space"),
            ("start_key:start", "ctrl+space"),
        ]);
        assert_eq!(
            ids(&bindings_to_release(&bindings, can_call_a_service)),
            ["start_key:start"]
        );
    }

    #[test]
    fn settings_from_before_the_write_time_was_kept_have_none() {
        let mut value = serde_json::to_value(crate::settings::get_default_settings()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("dictation_service_shortcuts_written_at");
        let settings: crate::settings::AppSettings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.dictation_service_shortcuts_written_at, None);
    }

    #[test]
    fn the_option_is_on_by_default() {
        assert!(crate::settings::get_default_settings().dictation_key_inserts);
    }

    #[test]
    fn settings_from_before_the_option_get_it_switched_on() {
        let mut value = serde_json::to_value(crate::settings::get_default_settings()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("dictation_key_inserts");
        let settings: crate::settings::AppSettings = serde_json::from_value(value).unwrap();
        assert!(settings.dictation_key_inserts);
    }
}
