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

use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use tauri::{AppHandle, Manager};

use crate::settings::ShortcutBinding;
use crate::tray::TrayIconState;

/// The dictation shortcuts to release and take back: the keys the two "end
/// dictation" services stand for (`services`, from
/// `insert_service::service_bindings`: the first start shortcut and the
/// first hold shortcut with a combination of its own, as registered, so one that isn't
/// registered is left alone: taking it back would register it), each once.
/// A shortcut that can't be its service's key equivalent stays DanyWhere's:
/// released, its press would reach no service (⌥Space on the company Mac,
/// 2026-11-13). DanyWhere, 2026-11-26: only so far that it ends as before;
/// the mode without Accessibility is parked.
pub fn bindings_to_release(services: &[ShortcutBinding]) -> Vec<ShortcutBinding> {
    let mut released: Vec<ShortcutBinding> = Vec::new();
    for binding in services {
        let can_insert =
            crate::insert_service::dictation_key_equivalent(&binding.current_binding).is_ok();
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
    /// the text didn't replace it (`selected_text::may_insert`).
    SelectionKept,
}

/// The text of the dictation recorded in this session
/// (`actions::RECORDING_SESSION`) is to go on the clipboard. Keyed by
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
fn waits_for_service(settings: &crate::settings::AppSettings) -> bool {
    waits_for_service_on(settings, crate::delivery::INSERT_SERVICE_AVAILABLE)
}

/// [`waits_for_service`] where the build offers the service if
/// `service_available`.
fn waits_for_service_on(settings: &crate::settings::AppSettings, service_available: bool) -> bool {
    crate::delivery::dictation_target(settings, service_available)
        == crate::delivery::DictationTarget::InsertService
}

// ---------------------------------------------------------------------------
// Releasing the dictation shortcuts while a locked recording runs
// ---------------------------------------------------------------------------

/// Whether the shortcuts should be released, as last requested.
static RELEASE_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Those released, if they are; the lock also serializes reconciliation.
static RELEASED: std::sync::Mutex<Option<Vec<ShortcutBinding>>> = std::sync::Mutex::new(None);

/// Whether a locked recording runs, as the coordinator last reported.
static RECORDING_LOCKED: AtomicBool = AtomicBool::new(false);

/// Serializes the decisions of the coordinator's reports and of the
/// front-app watch, so a late watch pass never releases the shortcuts after
/// the recording ended.
static DECIDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// How often the front-app watch looks which app is in front.
const FRONT_APP_POLL: std::time::Duration = std::time::Duration::from_millis(300);

/// The dictation shortcuts released right now, which the shortcuts that
/// follow the profile leave alone meanwhile (`shortcut::profile_sync`).
pub fn released_bindings() -> Vec<String> {
    RELEASED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .flatten()
        .map(|binding| binding.id.clone())
        .collect()
}

/// The transcription coordinator reports that a locked recording began
/// (`locked`) or ended, for whatever reason. Releases or takes back the
/// dictation shortcuts accordingly.
pub fn recording_locked_changed(app: &AppHandle, locked: bool) {
    let _deciding = DECIDING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    RECORDING_LOCKED.store(locked, Ordering::SeqCst);
    let session = crate::actions::current_recording_session();
    let front = decide(app, locked, session);
    if locked && front.is_some() {
        watch_front_app(app, session, front.map(|front| front.pid));
    }
}

/// Decides what the next press does and applies it; returns the app in
/// front when DanyWhere looked (a locked recording without Accessibility).
fn decide(app: &AppHandle, locked: bool, session: u64) -> Option<FrontApp> {
    let settings = crate::settings::get_settings(app);
    let release_wanted = releases_dictation_keys(
        waits_for_service(&settings),
        settings.dictation_key_inserts,
        locked,
    );
    let front = release_wanted.then(frontmost_app).flatten();
    let plan = second_press(
        release_wanted,
        front.as_ref(),
        settings.dictation_service_shortcuts_written_at,
        std::process::id() as i32,
    );
    match &plan {
        SecondPress::KeepAndCopy { app: name } => {
            info!("{name} was open before the services got their shortcuts; keeping the dictation shortcuts, the text goes on the clipboard.");
            CLIPBOARD_REQUEST.request_for_missed_shortcut(session, name.clone());
        }
        SecondPress::Release => CLIPBOARD_REQUEST.withdraw_missed_shortcut(session),
        // A dictation that just ended keeps its request for its text.
        SecondPress::Keep => {}
    }
    request_release(app, plan == SecondPress::Release);
    front
}

/// While the locked recording of `session` runs, decides again whenever
/// another app comes to the front: the user may switch from an app that
/// doesn't know the shortcut to one that does, or back.
fn watch_front_app(app: &AppHandle, session: u64, front_pid: Option<i32>) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("front-app-watch".into())
        .spawn(move || {
            let mut last_pid = front_pid;
            loop {
                std::thread::sleep(FRONT_APP_POLL);
                let _deciding = DECIDING
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if !RECORDING_LOCKED.load(Ordering::SeqCst)
                    || crate::actions::current_recording_session() != session
                {
                    return;
                }
                let pid = frontmost_app().map(|front| front.pid);
                if pid != last_pid {
                    last_pid = pid;
                    decide(&app, true, session);
                }
            }
        });
    if let Err(err) = spawned {
        warn!("Couldn't watch which app is in front: {err}");
    }
}

/// The app in front, through `NSWorkspace` (no permission needed).
#[cfg(target_os = "macos")]
fn frontmost_app() -> Option<FrontApp> {
    use objc2_app_kit::NSWorkspace;

    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let name = app
        .localizedName()
        .or_else(|| app.bundleIdentifier())
        .map(|name| name.to_string())
        .unwrap_or_default();
    Some(FrontApp {
        pid: app.processIdentifier(),
        name,
        launched_at: app.launchDate().map(|date| date.timeIntervalSince1970()),
    })
}

#[cfg(not(target_os = "macos"))]
fn frontmost_app() -> Option<FrontApp> {
    None
}

/// A safety net for the tray going idle: unless a locked recording runs,
/// the dictation shortcuts are DanyWhere's again.
pub fn dictation_went_idle(app: &AppHandle) {
    if !RECORDING_LOCKED.load(Ordering::SeqCst) && RELEASE_REQUESTED.load(Ordering::SeqCst) {
        request_release(app, false);
    }
}

/// Like the cancel shortcut's reconciliation: the work runs off the calling
/// thread (the coordinator's, which must not block on registration), and
/// each pass applies the latest request, so passes may run in any order.
fn request_release(app: &AppHandle, release: bool) {
    RELEASE_REQUESTED.store(release, Ordering::SeqCst);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        reconcile_release(&app);
    });
}

fn reconcile_release(app: &AppHandle) {
    let mut released = RELEASED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let wanted = RELEASE_REQUESTED.load(Ordering::SeqCst);
    if wanted == released.is_some() {
        return;
    }
    let bindings = match released.take() {
        Some(released) => released,
        None => {
            let settings = crate::settings::get_settings(app);
            let services: Vec<ShortcutBinding> = crate::insert_service::service_bindings(&settings)
                .into_iter()
                .filter_map(|(_, binding)| binding)
                .collect();
            bindings_to_release(&services)
        }
    };
    for binding in &bindings {
        let result = if wanted {
            crate::shortcut::unregister_shortcut(app, binding.clone())
        } else {
            crate::shortcut::register_shortcut(app, binding.clone())
        };
        // Taking back a shortcut that is registered already (e.g. after the
        // user changed it meanwhile) fails harmlessly.
        if let Err(err) = result {
            warn!("Dictation shortcut '{}': {err}", binding.id);
        }
    }
    if wanted {
        *released = Some(bindings);
    }
    if wanted {
        info!("Released the dictation shortcuts: their next press ends the dictation in the app.");
    } else {
        info!("Took the dictation shortcuts back.");
    }
}

// ---------------------------------------------------------------------------
// "Copy Last Transcript", and "Paste Last Transcript" where DanyWhere gets it
// ---------------------------------------------------------------------------

/// The dictation whose text "Copy Last Transcript" put on the clipboard.
static CLIPBOARD_REQUEST: ClipboardRequest = ClipboardRequest::new();

/// "Copy Last Transcript" was pressed; `session` is the current recording
/// session. During a dictation it ends the recording and has the text put
/// on the clipboard once it's ready, instead of pasted or kept for a
/// service; otherwise it puts the last dictation on the clipboard.
pub fn copy_last_transcript(app: &AppHandle, session: u64) {
    match copy_last_plan(crate::tray::dictation_phase(app)) {
        CopyLastPlan::CopyNow => crate::delivery::copy_last_transcript_now(app),
        CopyLastPlan::EndAndPutOnClipboard => {
            info!("Copy Last Transcript: ending the recording; its text goes on the clipboard.");
            CLIPBOARD_REQUEST.request(session);
            if let Some(coordinator) = app.try_state::<crate::TranscriptionCoordinator>() {
                coordinator.finish_recording();
            }
        }
        CopyLastPlan::PutOnClipboardWhenReady => {
            info!("Copy Last Transcript: the dictation's text goes on the clipboard once ready.");
            CLIPBOARD_REQUEST.request(session);
        }
    }
}

/// "Paste Last Transcript" reached DanyWhere; `session` as above. Without
/// Accessibility that happens only where its combination can't be the
/// service's shortcut, and it copies as before; otherwise it delivers the
/// last dictation as always.
pub fn paste_last_transcript(app: &AppHandle, session: u64) {
    let settings = crate::settings::get_settings(app);
    match paste_last_plan(waits_for_service(&settings)) {
        PasteLastPlan::Deliver => crate::delivery::deliver_last_transcript(app),
        PasteLastPlan::Copy => copy_last_transcript(app, session),
    }
}

/// Whether "Copy Last Transcript" asked for the text of the dictation of
/// `session`, which then goes on the clipboard instead of being pasted.
pub fn copies_instead_of_pasting(session: u64) -> bool {
    CLIPBOARD_REQUEST.copy_requested(session)
}

/// Called with a finished dictation's text, its profile's "Append" text
/// included (its end shortcut's, `end_keys`): puts it on the clipboard if
/// "Copy Last Transcript" asked for it during this `session`, or the app in
/// front didn't know the shortcut; returns why when it did.
pub fn put_on_clipboard_if_requested(
    app: &AppHandle,
    session: u64,
    text: &str,
) -> Option<ClipboardReason> {
    use tauri_plugin_clipboard_manager::ClipboardExt;

    let reason = CLIPBOARD_REQUEST.take(session)?;
    match app.clipboard().write_text(text.to_string()) {
        Ok(()) => {
            info!("Put the dictation on the clipboard ({reason:?}).");
            Some(reason)
        }
        Err(err) => {
            warn!("Couldn't put the dictation on the clipboard: {err}");
            None
        }
    }
}

/// The overlay after a dictation put on the clipboard. For "Copy Last
/// Transcript" the "on the clipboard" notice, or nothing when the user
/// switched notices off; for an app that didn't know the shortcut a notice
/// that names it, since restarting it is what helps.
pub fn show_on_clipboard_notice(app: &AppHandle, reason: &ClipboardReason) {
    match reason {
        // DanyWhere: a text kept from replacing the selection shows the same
        // "On the clipboard" notice.
        ClipboardReason::CopyLast | ClipboardReason::SelectionKept => {
            // The dictation's profile's notice (the paste thread keeps its
            // values).
            let settings = crate::app_profiles::dictation_settings(app);
            match crate::delivery::clipboard_notice_duration(&settings) {
                Some(duration) => crate::overlay::show_clipboard_notice(app, duration),
                None => crate::overlay::hide_recording_overlay(app),
            }
        }
        ClipboardReason::AppMissedShortcut { app: name } => crate::notices::raise(
            app,
            crate::notices::Notice::new(
                crate::notices::NoticeCode::AppMissedShortcut,
                crate::notices::NoticeSource::Dictation,
            )
            .with_detail(name.clone()),
        ),
    }
}

// ---------------------------------------------------------------------------
// The setting
// ---------------------------------------------------------------------------

/// What the dictation shortcuts' services do when nothing records: start a
/// recording or nothing.
#[tauri::command]
#[specta::specta]
pub fn change_dictation_service_when_idle_setting(
    app: AppHandle,
    choice: crate::settings::DictationServiceWhenIdle,
) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.dictation_service_when_idle = choice;
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Switches "Dictation shortcut also inserts" on or off and gives the "end
/// dictation" services their shortcuts, or takes them away.
#[tauri::command]
#[specta::specta]
pub fn change_dictation_key_inserts_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.dictation_key_inserts = enabled;
    crate::settings::write_settings(&app, settings);
    crate::insert_service::sync_dictation_service_shortcuts(&app);
    Ok(())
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
pub fn end_key_insertions(
    settings: &crate::settings::AppSettings,
    values: &crate::profiles::ProfileValues,
    service_available: bool,
    input_method_added: bool,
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
        bindings_to_release(&services)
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
fn values_of_scope(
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

/// How each end shortcut of `scope` (none: the values in use) inserts now
/// ([`end_key_insertions`]), for the end shortcuts' list.
#[tauri::command]
#[specta::specta]
pub async fn get_end_key_insertions(
    app: AppHandle,
    scope: Option<crate::profile_layers::Scope>,
) -> Vec<EndKeyInsertionOf> {
    let settings = crate::settings::get_settings(&app);
    let values = values_of_scope(&settings, scope.as_ref());
    let added = tauri::async_runtime::spawn_blocking(|| crate::input_method::current().added())
        .await
        .unwrap_or_else(|e| {
            warn!("Asking whether the input source is added stopped: {e}");
            false
        });
    end_key_insertions(
        &settings,
        &values,
        crate::delivery::INSERT_SERVICE_AVAILABLE,
        added,
    )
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
        let mut settings = crate::accessibility::testing::settings_without_accessibility();
        settings.dictation_key_inserts = true;
        settings
    }

    fn insertions(
        settings: &crate::settings::AppSettings,
        start: &str,
        added: bool,
    ) -> Vec<(String, EndKeyInsertion)> {
        end_key_insertions(settings, &scope_values(settings, start), true, added)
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
        assert!(
            end_key_insertions(&with, &scope_values(&with, "ctrl+space"), true, true).is_empty()
        );
        let without = without_accessibility();
        assert!(end_key_insertions(
            &without,
            &scope_values(&without, "ctrl+space"),
            false,
            false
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
    fn a_shortcut_with_only_option_is_never_released() {
        // ⌥Space types a character, so it can't call a service (the user's
        // test on the company Mac, 2026-11-13); released, it would end nothing.
        let bindings = services(&[
            ("start_key:start", "option+space"),
            ("hold_key:hold_post", "ctrl+shift+space"),
        ]);
        assert_eq!(ids(&bindings_to_release(&bindings)), ["hold_key:hold_post"]);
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
        assert_eq!(ids(&bindings_to_release(&bindings)), ["start_key:start"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_defaults_use_control_instead_of_option() {
        // ⌥ shortcuts can't insert without Accessibility (user, 2026-11-13:
        // "Überall, wo jetzt Option ist, einfach Control nehmen").
        let settings = crate::settings::get_default_settings();
        for (id, binding) in &settings.bindings {
            assert!(
                !binding.default_binding.contains("option"),
                "{id}: {}",
                binding.default_binding
            );
        }
        // The start and hold shortcuts (`start_keys`) too.
        let keys: Vec<&str> = settings
            .start_keys
            .iter()
            .map(|key| key.shortcut.as_str())
            .chain(settings.hold_keys.iter().map(|key| key.shortcut.as_str()))
            .collect();
        assert_eq!(keys, ["ctrl+space", "ctrl+space", "ctrl+shift+space"]);
        assert_eq!(
            settings.bindings["paste_last_transcript"].default_binding,
            "ctrl+shift+v"
        );
        assert_eq!(
            settings.bindings["cycle_word_list"].default_binding,
            "ctrl+shift+l"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn every_default_dictation_shortcut_can_insert() {
        let settings = crate::settings::get_default_settings();
        let services: Vec<ShortcutBinding> = crate::insert_service::service_bindings(&settings)
            .into_iter()
            .filter_map(|(_, binding)| binding)
            .collect();
        assert_eq!(services.len(), 2);
        assert_eq!(bindings_to_release(&services).len(), 2);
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
