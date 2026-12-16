//! DanyWhere: the app's side of the dictation shortcut's second press
//! without Accessibility (strand W4c, 2026-12-02): releasing and taking
//! back the shortcuts while a locked recording runs, watching the app in
//! front, and "Copy Last Transcript" and "Paste Last Transcript" where
//! DanyWhere gets them. What to do is decided in the core
//! (`dictation_key_inserts`); this does it with the running app.

use std::sync::atomic::{AtomicBool, Ordering};

use log::{info, warn};
use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;
use crate::app_surface::SurfaceExt;
use danywhere_core::dictation_key_inserts::{
    bindings_to_release, copy_last_plan, paste_last_plan, releases_dictation_keys, second_press,
    waits_for_service, ClipboardReason, CopyLastPlan, FrontApp, PasteLastPlan, SecondPress,
};
use danywhere_core::settings::ShortcutBinding;

/// Whether `keys` can be a service's key equivalent, so that their press in
/// an app calls the "end dictation" service (`insert_service`).
pub fn can_call_a_service(keys: &str) -> bool {
    danywhere_platform::insert_service::dictation_key_equivalent(keys).is_ok()
}

// ---------------------------------------------------------------------------
// Releasing the dictation shortcuts while a locked recording runs
// ---------------------------------------------------------------------------

/// Whether the shortcuts should be released, as last requested.
static RELEASE_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Those released, if they are; the lock also serializes reconciliation.
/// Taken on the shortcuts' thread only (`shortcut::work`): its passes read
/// it (`released_bindings`), and its reconciliation runs there.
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
    let session = crate::actions::current_recording_session(app);
    let front = decide(app, locked, session);
    if locked && front.is_some() {
        watch_front_app(app, session, front.map(|front| front.pid));
    }
}

/// Decides what the next press does and applies it; returns the app in
/// front when DanyWhere looked (a locked recording without Accessibility).
fn decide(app: &AppHandle, locked: bool, session: u64) -> Option<FrontApp> {
    let settings = crate::settings_store::get_settings(app);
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
            crate::app_ports::dictation_state(app)
                .clipboard_request()
                .request_for_missed_shortcut(session, name.clone());
        }
        SecondPress::Release => crate::app_ports::dictation_state(app)
            .clipboard_request()
            .withdraw_missed_shortcut(session),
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
                    || crate::actions::current_recording_session(&app) != session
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

/// The dictation went idle (the coordinator's phase), however it ended: a
/// safety net, unless a locked recording runs, the dictation shortcuts are
/// DanyWhere's again.
pub fn dictation_went_idle(app: &AppHandle) {
    if !RECORDING_LOCKED.load(Ordering::SeqCst) && RELEASE_REQUESTED.load(Ordering::SeqCst) {
        request_release(app, false);
    }
}

/// Like the cancel shortcut's reconciliation: the work runs on the
/// shortcuts' thread (`shortcut::work`; the coordinator's must not block on
/// registration), in the order it was asked for, so only that thread ever
/// holds [`RELEASED`]; each pass applies the latest request.
fn request_release(app: &AppHandle, release: bool) {
    RELEASE_REQUESTED.store(release, Ordering::SeqCst);
    let work = crate::shortcut::work::app_work(app);
    let app = app.clone();
    work.send("release the dictation shortcuts", move || {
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
            let settings = crate::settings_store::get_settings(app);
            let services: Vec<ShortcutBinding> =
                danywhere_platform::insert_service::service_bindings(&settings)
                    .into_iter()
                    .filter_map(|(_, binding)| binding)
                    .collect();
            bindings_to_release(&services, can_call_a_service)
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

/// "Copy Last Transcript" was pressed; `session` is the current recording
/// session. During a dictation it ends the recording and has the text put
/// on the clipboard once it's ready, instead of pasted or kept for a
/// service; otherwise it puts the last dictation on the clipboard.
pub fn copy_last_transcript(app: &AppHandle, session: u64) {
    match copy_last_plan(app.dictation_phase()) {
        CopyLastPlan::CopyNow => crate::app_delivery::copy_last_transcript_now(app),
        CopyLastPlan::EndAndPutOnClipboard => {
            info!("Copy Last Transcript: ending the recording; its text goes on the clipboard.");
            crate::app_ports::dictation_state(app)
                .clipboard_request()
                .request(session);
            if let Some(coordinator) = app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>() {
                coordinator.finish_recording();
            }
        }
        CopyLastPlan::PutOnClipboardWhenReady => {
            info!("Copy Last Transcript: the dictation's text goes on the clipboard once ready.");
            crate::app_ports::dictation_state(app)
                .clipboard_request()
                .request(session);
        }
    }
}

/// "Paste Last Transcript" reached DanyWhere; `session` as above. Without
/// Accessibility that happens only where its combination can't be the
/// service's shortcut, and it copies as before; otherwise it delivers the
/// last dictation as always.
pub fn paste_last_transcript(app: &AppHandle, session: u64) {
    let settings = crate::settings_store::get_settings(app);
    match paste_last_plan(waits_for_service(&settings)) {
        PasteLastPlan::Deliver => crate::app_delivery::deliver_last_transcript(app),
        PasteLastPlan::Copy => copy_last_transcript(app, session),
    }
}

/// Whether "Copy Last Transcript" asked for the text of the dictation of
/// `session`, which then goes on the clipboard instead of being pasted.
pub fn copies_instead_of_pasting(app: &AppHandle, session: u64) -> bool {
    crate::app_ports::dictation_state(app)
        .clipboard_request()
        .copy_requested(session)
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
    let reason = crate::app_ports::dictation_state(app)
        .clipboard_request()
        .take(session)?;
    // On the dictation's paste thread: waits for a paste under way.
    let host = crate::app_ports::platform::host(app);
    match danywhere_platform::clipboard_copy::copy_now(&host, text) {
        Ok(danywhere_platform::clipboard_copy::Copied::NothingToCopy) => {
            info!("The dictation is empty; nothing put on the clipboard ({reason:?}).");
            None
        }
        Ok(danywhere_platform::clipboard_copy::Copied::Superseded) => {
            info!(
                "Something newer was copied; the dictation stays off the clipboard ({reason:?})."
            );
            None
        }
        Ok(danywhere_platform::clipboard_copy::Copied::Written) => {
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
/// that names it, since restarting it is what helps. `settings` are the
/// dictation's (its profile's notice).
pub fn show_on_clipboard_notice(
    app: &AppHandle,
    settings: &danywhere_core::settings::AppSettings,
    reason: &ClipboardReason,
) {
    match reason {
        // DanyWhere: a text kept from replacing the selection shows the same
        // "On the clipboard" notice.
        ClipboardReason::CopyLast | ClipboardReason::SelectionKept => {
            match danywhere_core::delivery::clipboard_notice_duration(settings) {
                Some(duration) => app.show_clipboard_notice(duration),
                None => app.hide_overlay(),
            }
        }
        ClipboardReason::AppMissedShortcut { app: name } => danywhere_core::notices::raise(
            &AppSide::of(app),
            danywhere_core::notices::Notice::new(
                danywhere_core::notices::NoticeCode::AppMissedShortcut,
                danywhere_core::notices::NoticeSource::Dictation,
            )
            .with_detail(name.clone()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Copy Last Transcript" in the menu bar runs the one function its
    /// shortcut runs, [`copy_last_transcript`]: with what the end shortcut
    /// appends, with the sound and the notice; the tray has no copy of its
    /// own any more.
    #[test]
    fn the_menu_bars_copy_last_transcript_is_the_shortcuts() {
        let lib = include_str!("lib.rs");
        let item = lib
            .split("\"copy_last_transcript\" => {")
            .nth(1)
            .expect("the menu bar's item");
        let body = &item[..item.find('}').expect("its end")];
        assert!(
            body.contains("crate::app_dictation_keys::copy_last_transcript("),
            "{body}"
        );
        assert!(!include_str!("tray.rs").contains("pub fn copy_last_transcript"));
    }

    /// The service bindings of `pairs`, in order.
    fn services(pairs: &[(&str, &str)]) -> Vec<ShortcutBinding> {
        pairs
            .iter()
            .map(|(id, keys)| ShortcutBinding {
                id: id.to_string(),
                name: String::new(),
                description: String::new(),
                default_binding: keys.to_string(),
                current_binding: keys.to_string(),
            })
            .collect()
    }

    fn ids(bindings: &[ShortcutBinding]) -> Vec<&str> {
        bindings.iter().map(|b| b.id.as_str()).collect()
    }

    #[test]
    fn a_shortcut_with_only_option_is_never_released() {
        // ⌥Space types a character, so it can't call a service (the user's
        // test on the company Mac, 2026-11-13); released, it would end nothing.
        let bindings = services(&[
            ("start_key:start", "option+space"),
            ("hold_key:hold_post", "ctrl+shift+space"),
        ]);
        assert_eq!(
            ids(&bindings_to_release(&bindings, can_call_a_service)),
            ["hold_key:hold_post"]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_macos_defaults_use_control_instead_of_option() {
        // ⌥ shortcuts can't insert without Accessibility (user, 2026-11-13:
        // "Überall, wo jetzt Option ist, einfach Control nehmen").
        let settings = danywhere_core::settings::get_default_settings();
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
        // A new installation has one combination (2026-12-16).
        assert_eq!(keys, ["ctrl+space", "ctrl+space"]);
        assert_eq!(
            settings.bindings["paste_last_transcript"].default_binding,
            "ctrl+shift+v"
        );
        assert_eq!(
            settings.bindings["cycle_profile"].default_binding,
            "ctrl+shift+l"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn every_default_dictation_shortcut_can_insert() {
        let settings = danywhere_core::settings::get_default_settings();
        let services: Vec<ShortcutBinding> =
            danywhere_platform::insert_service::service_bindings(&settings)
                .into_iter()
                .filter_map(|(_, binding)| binding)
                .collect();
        // One combination since 2026-12-16 (⌃Space), two of variant b.
        assert_eq!(services.len(), 1);
        assert_eq!(bindings_to_release(&services, can_call_a_service).len(), 1);
        let before = danywhere_core::end_keys::with_variant_b_keys(settings);
        let services: Vec<ShortcutBinding> =
            danywhere_platform::insert_service::service_bindings(&before)
                .into_iter()
                .filter_map(|(_, binding)| binding)
                .collect();
        assert_eq!(services.len(), 2);
        assert_eq!(bindings_to_release(&services, can_call_a_service).len(), 2);
    }
}
