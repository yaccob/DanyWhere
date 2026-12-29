//! Keyboard shortcut management module
//!
//! This module provides a unified interface for keyboard shortcuts with
//! multiple backend implementations:
//!
//! - `tauri`: Uses Tauri's built-in global-shortcut plugin
//! - `handy_keys`: Uses the handy-keys library for more control
//!
//! The active implementation is determined by the `keyboard_implementation`
//! setting and can be changed at runtime.
//!
//! DanyWhere: each backend, and "None", implements
//! `backend::ShortcutBackend`, and `backend::for_implementation` is the one
//! place that picks one. Several shortcuts are registered through the one
//! loop `backend::register_all`. Starting and switching the backend and the
//! cancel shortcut run against `lifecycle::ShortcutHost`, the shortcuts that
//! follow the profile through `profile_sync::Following`, so all of it is
//! tested without the app. What registers or lets go of them while the app
//! runs does so on the shortcuts' own thread (`work`), one job after the
//! other, which the main thread never waits for.

pub(crate) mod backend;
pub(crate) mod cancel;
/// The debug builds' door's keys (`app_ports::update_install::drive`).
#[cfg(debug_assertions)]
pub(crate) mod door;
mod handler;
pub mod handy_keys;
pub mod input_method_keys;
pub(crate) mod lease;
mod lifecycle;
pub mod profile_sync;
pub mod tauri_impl;
pub mod typed_keys;
pub(crate) mod work;

use log::{info, warn};
use serde::Serialize;
use specta::Type;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use tauri::Manager;

use danywhere_core::settings;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};

// Note: Commands are accessed via shortcut::handy_keys:: in lib.rs

/// Marker state to track if shortcuts have been initialized.
pub struct ShortcutsInitialized;

/// Initialize shortcuts using the configured implementation, once: whoever
/// asks first does it, the app's start ([`register_at_start`]) or the main
/// window's page (the command `initialize_shortcuts`); a later call does
/// nothing (`lifecycle::initialize`). Returns whether this call did it.
pub fn initialize(app: &AppHandle) -> bool {
    lifecycle::initialize(&lifecycle::AppHost(app))
}

/// DanyWhere: registers the shortcuts at the app's start when the setup is
/// complete and the permissions are there
/// (`danywhere_core::shortcut_startup`); otherwise the main window's page
/// does once they are, as it always did. Until 0.9.4 only the page
/// registered them, and a page that never got through its start script left
/// the app without shortcuts and without a notice.
pub fn register_at_start(app: &AppHandle) {
    danywhere_core::shortcut_startup::register_at_start(
        &crate::settings_store::get_settings(app),
        danywhere_core::append_text::KeyPlatform::current(),
        &crate::app_ports::AppSide::of(app),
        &lifecycle::AtStart(&lifecycle::AppHost(app)),
    );
}

/// Whether the recording lifecycle currently wants the cancel shortcut.
/// Written synchronously by start/stop, so it always holds the latest request.
static CANCEL_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Whether the cancel shortcut is actually registered with the backend,
/// kept in Tauri's state (`run`); its lock also serializes reconciliation
/// passes.
#[cfg(not(target_os = "linux"))]
fn cancel_registered(app: &AppHandle) -> tauri::State<'_, cancel::CancelShortcut> {
    app.state::<cancel::CancelShortcut>()
}

/// Register the cancel shortcut (called when recording starts)
pub fn register_cancel_shortcut(app: &AppHandle) {
    // Track recording lifecycle independently of the current implementation so
    // switching implementations mid-recording cannot leave stale fallback state.
    crate::app_ports::secure_input::register_cancel_fallback(app);

    CANCEL_REQUESTED.store(true, Ordering::SeqCst);
    schedule_cancel_reconcile(app);
    // DanyWhere: the end shortcuts too, like Escape only while recording.
    profile_sync::set_recording(app, true);
}

/// Unregister the cancel shortcut (called when recording stops)
pub fn unregister_cancel_shortcut(app: &AppHandle) {
    crate::app_ports::secure_input::unregister_cancel_fallback(app);

    CANCEL_REQUESTED.store(false, Ordering::SeqCst);
    schedule_cancel_reconcile(app);
    profile_sync::set_recording(app, false);
}

/// Apply the requested cancel state off the calling thread. Start and stop run
/// on the shortcut handler thread, which must not block on registration, so the
/// work goes to the shortcuts' thread (`work`), in the order it was asked
/// for; each pass applies the latest request all the same.
fn schedule_cancel_reconcile(app: &AppHandle) {
    let work = work::app_work(app);
    let app = app.clone();
    work.send("reconcile the cancel shortcut", move || {
        reconcile_cancel_shortcut(&app);
    });
}

/// DanyWhere: runs `work` off the shortcut handler thread. Shortcut actions
/// run on the handy-keys manager thread, which also serves registrations, so
/// an action whose work registers or unregisters shortcuts, directly or
/// through a settings change, would wait for itself and every shortcut would
/// stop (2026-11-15, ⌃⌥A). The same rule as `schedule_cancel_reconcile`.
pub fn off_handler_thread(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(work);
}

fn reconcile_cancel_shortcut(app: &AppHandle) {
    // Cancel shortcut is disabled on Linux due to instability with dynamic shortcut registration
    #[cfg(target_os = "linux")]
    let _ = app;

    #[cfg(not(target_os = "linux"))]
    {
        let state = cancel_registered(app);
        let mut registered = state.pass();
        let requested = CANCEL_REQUESTED.load(Ordering::SeqCst);
        if requested == *registered {
            return;
        }

        let settings = crate::settings_store::get_settings(app);
        let Some(cancel_binding) = settings.bindings.get("cancel").cloned() else {
            return;
        };
        let backend = backend::for_implementation(app, settings.keyboard_implementation);
        lifecycle::reconcile_cancel(
            backend.as_ref(),
            &cancel_binding,
            requested,
            &mut registered,
        );
    }
}

/// DanyWhere: the keys `given_back` to the app in front (`lease`) are taken
/// anew: on the shortcuts' thread, Escape is registered as the recording wants
/// it now, also where it wasn't among them, since none was meanwhile. Linux
/// registers none.
fn cancel_after_giving_back(app: &AppHandle, given_back: &[ShortcutBinding]) {
    #[cfg(target_os = "linux")]
    let _ = given_back;
    #[cfg(not(target_os = "linux"))]
    {
        let state = cancel_registered(app);
        lifecycle::forget_cancel(given_back, &mut state.pass());
    }
    reconcile_cancel_shortcut(app);
}

/// DanyWhere: takes Escape off for the moment of a key of DanyWhere's it
/// would hear (`own_keys`, the cancel shortcut set to Enter or Tab), while
/// it is registered; [`put_back_cancel`] registers it again if a recording
/// still asks for it. Whether it was there to take off. Linux registers no
/// cancel shortcut.
pub(crate) fn take_off_cancel(
    app: &AppHandle,
    key: danywhere_core::append_text::AppendKey,
) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    {
        let _ = (app, key);
        Ok(false)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let work = work::app_work(app);
        let app = app.clone();
        work.ask(
            "take the cancel shortcut off for a key of DanyWhere's",
            work::WAIT_LIMIT,
            move || take_off_cancel_here(&app, key),
        )
        .unwrap_or_else(|| Err("the shortcuts' thread didn't answer in time".to_string()))
    }
}

/// [`take_off_cancel`] on the shortcuts' thread.
#[cfg(not(target_os = "linux"))]
fn take_off_cancel_here(
    app: &AppHandle,
    key: danywhere_core::append_text::AppendKey,
) -> Result<bool, String> {
    let state = cancel_registered(app);
    let mut registered = state.pass();
    if !*registered {
        return Ok(false);
    }
    let settings = crate::settings_store::get_settings(app);
    let Some(cancel) = settings.bindings.get("cancel") else {
        return Ok(false);
    };
    if !danywhere_core::own_keys::heard_by(&cancel.current_binding, key) {
        return Ok(false);
    }
    backend::for_implementation(app, settings.keyboard_implementation)
        .unregister(cancel)
        .map_err(|err| format!("cancel: {err}"))?;
    *registered = false;
    Ok(true)
}

/// DanyWhere: whether Escape, registered now, would hear `key` (the cancel
/// shortcut set to Enter or Tab), asked where nothing can be taken off (the
/// main thread): never waiting for the lock of a reconciliation; `None`
/// while one holds it. Linux registers no cancel shortcut.
pub(crate) fn cancel_lies_on(
    app: &AppHandle,
    key: danywhere_core::append_text::AppendKey,
) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        let _ = (app, key);
        Some(false)
    }

    #[cfg(not(target_os = "linux"))]
    {
        let registered = cancel_registered(app).registered_now()?;
        if !registered {
            return Some(false);
        }
        let settings = crate::settings_store::get_settings(app);
        Some(
            settings.bindings.get("cancel").is_some_and(|cancel| {
                danywhere_core::own_keys::heard_by(&cancel.current_binding, key)
            }),
        )
    }
}

/// DanyWhere: Escape as the recording wants it now, after
/// [`take_off_cancel`].
pub(crate) fn put_back_cancel(app: &AppHandle) {
    reconcile_cancel_shortcut(app);
}

/// Register a shortcut using the appropriate implementation
pub fn register_shortcut(app: &AppHandle, binding: ShortcutBinding) -> Result<(), String> {
    backend::active(app).register(&binding)
}

/// Unregister a shortcut using the appropriate implementation
pub fn unregister_shortcut(app: &AppHandle, binding: ShortcutBinding) -> Result<(), String> {
    let backend = backend::active(app);
    backend.unregister(&binding)?;
    backend.let_go(&binding);
    Ok(())
}

// ============================================================================
// Binding Management Commands
// ============================================================================

#[derive(Serialize, Type)]
pub struct BindingResponse {
    success: bool,
    binding: Option<ShortcutBinding>,
    error: Option<String>,
}

/// Changes the shortcut of the binding `id` to `binding` and registers it
/// where it applies; the work of the command `change_binding`
/// (`commands::shortcuts`). Waits for the shortcuts' thread
/// (`work::WAIT_LIMIT`): never call it on the main thread.
pub fn change_binding_to(
    app: AppHandle,
    id: String,
    binding: String,
) -> Result<BindingResponse, String> {
    // DanyWhere: an empty binding is "no combination", which a shortcut
    // whose factory has none comes back to with its factory button ("Remove
    // All Pieces", "End Without Inserting"); every other shortcut needs one.
    let binding = binding.trim().to_string();
    if binding.is_empty() && !may_have_none(&id) {
        return Err("Binding cannot be empty".to_string());
    }

    let settings = crate::settings_store::get_settings(&app);

    // Get the binding to modify, or create it from defaults if it doesn't exist
    let binding_to_modify = match settings.bindings.get(&id) {
        Some(binding) => binding.clone(),
        None => {
            // Try to get the default binding for this id
            let default_settings = settings::get_default_settings();
            match default_settings.bindings.get(&id) {
                Some(default_binding) => {
                    warn!(
                        "Binding '{}' not found in settings, creating from defaults",
                        id
                    );
                    default_binding.clone()
                }
                None => {
                    let error_msg = format!("Binding with id '{}' not found in defaults", id);
                    warn!("change_binding error: {}", error_msg);
                    return Ok(BindingResponse {
                        success: false,
                        binding: None,
                        error: Some(error_msg),
                    });
                }
            }
        }
    };

    // If this is the cancel binding, just update the settings and return
    // It's managed dynamically, so we don't register/unregister here
    if id == "cancel" {
        if let Some(mut b) = settings.bindings.get(&id).cloned() {
            b.current_binding = binding;
            crate::settings_store::update_settings(&app, |settings| {
                settings.bindings.insert(id.clone(), b.clone());
                Ok(())
            })?;
            crate::app_ports::secure_input::reconcile_fallback(&app);
            return Ok(BindingResponse {
                success: true,
                binding: Some(b.clone()),
                error: None,
            });
        }
    }

    // DanyWhere: without Accessibility "Paste Last Transcript" is the "Insert
    // Last Dictation" service's shortcut, so it must be one a service can
    // have.
    if id == danywhere_platform::insert_service::PASTE_LAST_BINDING {
        if let Err(e) = danywhere_platform::insert_service::check_paste_last_change(
            &settings,
            &binding,
            danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
        ) {
            warn!("change_binding: refused {binding} for {id}: {e}");
            return Err(e);
        }
    }

    // Validate the new shortcut for the current keyboard implementation;
    // no combination needs none.
    if !binding.is_empty() {
        if let Err(e) =
            validate_shortcut_for_implementation(&binding, settings.keyboard_implementation)
        {
            warn!("change_binding validation error: {}", e);
            return Err(e);
        }
    }

    // DanyWhere: one of the whole app's shortcuts may share no press with
    // another of them nor with a shortcut of the defaults or any profile
    // (`app_keys`), as a profile's shortcut is checked against them.
    if danywhere_core::app_keys::is_app_binding(&id) {
        // While a recording runs, the keys of the workflow it kept stay
        // registered until rest (`profile_sync::desired_in`).
        let running = crate::shortcut::profile_sync::kept_workflows(&app).followed();
        if let Err(e) =
            danywhere_core::app_keys::check_while(&settings, &id, &binding, running.as_ref())
        {
            warn!("change_binding: refused {binding} for {id}: {e}");
            return Err(e);
        }
    }

    // Create an updated binding
    let mut updated_binding = binding_to_modify.clone();
    updated_binding.current_binding = binding;
    let (before, settings) = crate::settings_store::update_settings(&app, |settings| {
        settings
            .bindings
            .insert(id.clone(), updated_binding.clone());
        Ok(())
    })?;
    let previous = before.bindings.get(&id).cloned();
    let tried = updated_binding.current_binding.clone();

    // DanyWhere: the shortcuts follow the profile that applies now
    // (`profile_sync`), which unregisters the old keys and registers the new
    // ones where they apply. A change ends a capture in the settings, so the
    // others come back too. Where the new keys can't be registered, the
    // shortcuts' thread puts the old ones back in the same job; past the
    // limit the window hears of that as of every stored change
    // (`SettingsChanged`).
    match profile_sync::changed(&app, id.clone(), tried, previous) {
        profile_sync::ChangeOutcome::Registered => {}
        profile_sync::ChangeOutcome::Failed(e) => {
            return Ok(BindingResponse {
                success: false,
                binding: None,
                error: Some(format!("Failed to register shortcut: {e}")),
            });
        }
        profile_sync::ChangeOutcome::NotKnownYet => warn!(
            "change_binding: {id} changed, not known yet whether it registered; \
             it is put back and the window told where it doesn't"
        ),
    }
    if !updated_binding.current_binding.is_empty()
        && !backend::registers_binding(
            &id,
            &settings,
            danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
        )
    {
        info!(
            "{id}: {} goes to the app in front, not to DanyWhere.",
            updated_binding.current_binding
        );
    }

    // Synchronize any active Secure Input shadows.
    crate::app_ports::secure_input::reconcile_fallback(&app);
    // DanyWhere: "Insert Last Dictation" carries "Paste Last Transcript"
    // (the start and hold shortcuts' services follow their own commands).
    // On the main thread, as every other change of them, without waiting
    // for it: this runs beside it (`commands::shortcuts`).
    if id == danywhere_platform::insert_service::PASTE_LAST_BINDING {
        let on_main = app.clone();
        let handed = app.run_on_main_thread(move || {
            danywhere_platform::insert_service::sync_dictation_service_shortcuts(
                &crate::app_ports::AppSide::of(&on_main),
            );
        });
        if let Err(e) = handed {
            warn!("change_binding: the services' shortcuts weren't brought in line: {e}");
        }
    }

    // Return the updated binding
    Ok(BindingResponse {
        success: true,
        binding: Some(updated_binding),
        error: None,
    })
}

/// DanyWhere: whether the shortcut `id` may be without a combination: one
/// whose factory setting has none, and "End Without Inserting", which has
/// none where "Add to Context" took its combination and may have none
/// where it kept it (`danywhere_core::context_keys`).
fn may_have_none(id: &str) -> bool {
    id == danywhere_core::context_keys::COPY_LAST_BINDING
        || settings::get_default_settings()
            .bindings
            .get(id)
            .is_some_and(|binding| binding.default_binding.is_empty())
}

/// Switches to the keyboard implementation named `implementation`, with the
/// rollback to Tauri when handy-keys can't start (`lifecycle::switch`); the
/// work of the command `change_keyboard_implementation_setting`.
/// Runs on the shortcuts' thread (`work`), after the work asked for before
/// it, and waits for it at most [`SWITCH_LIMIT`]: never call it on the main
/// thread.
pub fn switch_keyboard_implementation(
    app: &AppHandle,
    implementation: &str,
) -> Result<ImplementationChangeResult, danywhere_core::notices::ShortcutsFailure> {
    let work = work::app_work(app);
    let app = app.clone();
    let implementation = implementation.to_string();
    work.ask(
        "switch the keyboard implementation",
        SWITCH_LIMIT,
        move || lifecycle::switch(&lifecycle::AppHost(&app), &implementation),
    )
    .unwrap_or_else(|| Err(not_in_time("The shortcuts didn't answer in time")))
}

/// How long a switch of the keyboard implementation may take: every
/// shortcut let go of and registered anew.
const SWITCH_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Unregister every binding while the user is recording a new shortcut in
/// the UI, so no existing shortcut can fire — or swallow the keystrokes —
/// mid-capture. The "cancel" binding is untouched: it is managed dynamically
/// by the recording lifecycle.
///
/// DanyWhere: waits for the shortcuts' thread at most
/// `work::WAIT_LIMIT`, and fails after it, having asked for them back;
/// never call it on the main thread.
pub fn suspend_all_shortcuts(
    app: &AppHandle,
) -> Result<(), danywhere_core::notices::ShortcutsFailure> {
    // DanyWhere: what is registered is the profile's that applies now. A
    // field that listened while a dictation shortcut may still be
    // registered would start a dictation with the keys it records.
    if profile_sync::suspend(app) {
        Ok(())
    } else {
        resume_all_shortcuts(app);
        Err(not_in_time(
            "The shortcuts didn't go off in time; try again.",
        ))
    }
}

/// DanyWhere: a wait for the shortcuts' thread that ran out, which trying
/// again may get past (`ShortcutsFailureKind::NotInTime`).
fn not_in_time(message: &str) -> danywhere_core::notices::ShortcutsFailure {
    danywhere_core::notices::ShortcutsFailure::new(
        danywhere_core::notices::ShortcutsFailureKind::NotInTime,
        message,
    )
}

#[cfg(test)]
mod not_in_time_tests {
    use danywhere_core::notices::{NoticeCause, ShortcutsFailureKind};

    /// DanyWhere: the shortcuts that didn't go off in time are the
    /// person's to try again, not a fault to report.
    #[test]
    fn shortcuts_that_didn_t_answer_in_time_are_tried_again_not_reported() {
        let failure = super::not_in_time("The shortcuts didn't go off in time; try again.");
        assert_eq!(failure.kind, ShortcutsFailureKind::NotInTime);
        assert_eq!(failure.cause, NoticeCause::Person);
        assert_eq!(
            failure.message,
            "The shortcuts didn't go off in time; try again."
        );
    }
}

/// Re-register every binding from settings after shortcut recording ends.
/// Registering an already-registered shortcut fails cleanly in both
/// implementations, so this is idempotent and safe on every exit path.
///
/// DanyWhere: on the shortcuts' thread, without waiting for it.
pub fn resume_all_shortcuts(app: &AppHandle) {
    // DanyWhere: those of the profile that applies now (`profile_sync`).
    profile_sync::resume_in_order(app);
}

// ============================================================================
// Keyboard Implementation Switching
// ============================================================================

/// Result of changing keyboard implementation
#[derive(Serialize, Type)]
pub struct ImplementationChangeResult {
    pub success: bool,
    /// List of binding IDs that were reset to defaults due to incompatibility
    pub reset_bindings: Vec<String>,
    /// The keys of workflows the person changed that the new implementation
    /// can't register: they stay in the workflow and do nothing now
    pub keys_lost: Vec<String>,
}

// ============================================================================
// Validation Helpers
// ============================================================================

/// Validate a shortcut for a specific implementation
pub(crate) fn validate_shortcut_for_implementation(
    raw: &str,
    implementation: KeyboardImplementation,
) -> Result<(), String> {
    implementation.check_shortcut(raw)
}

// "Continue without Accessibility" (`accessibility_choice`).

// ============================================================================
// General Settings Commands
// ============================================================================

/// Applies the appearance setting to the native window chrome (title bar), which
/// CSS `data-theme` cannot reach. `System` clears the override so the window
/// follows the OS. Call this on startup and whenever the setting changes to keep
/// the title bar in sync with the in-app palette.
///
/// On Windows this themes the title bar only. On macOS `set_theme` sets
/// `NSApp.appearance` app-wide, which is what we want here: it darkens the title
/// bar and keeps the overlay in step. Linux is left to `data-theme` alone, since
/// its window theming is backend-dependent and unreliable.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn apply_window_theme(app: &AppHandle, theme: settings::Theme) {
    let window_theme = match theme {
        settings::Theme::System => None,
        settings::Theme::Light => Some(tauri::Theme::Light),
        settings::Theme::Dark => Some(tauri::Theme::Dark),
    };
    for (label, window) in app.webview_windows() {
        // DanyWhere: every window with a title bar; the overlay has none.
        if !danywhere_core::app_windows::is_own(&label) {
            continue;
        }
        if let Err(e) = window.set_theme(window_theme) {
            warn!("Failed to apply window theme to {label}: {}", e);
        }
    }
}

/// Registers what follows the profile's values after `settings` changed:
/// DanyWhere: the shortcut that turns choosing the profile by application
/// on and off only while applications are assigned, the instruction
/// shortcuts only while post-processing can run (`instruction_keys::taken`);
/// all through the shortcuts that follow the profile (`profile_sync`), which
/// read the stored settings. (The switch "Post Processing" and its command
/// gave way to `post_process_mode` on 2026-11-26.)
pub fn sync_post_process_shortcuts(app: &AppHandle, settings: &settings::AppSettings) {
    let _ = settings;
    profile_sync::sync_now(app);
}

#[cfg(test)]
mod tests {
    use handy_keys::Hotkey;
    use tauri_plugin_global_shortcut::Shortcut;

    // DanyWhere: this system's factory end shortcuts (`end_keys`) are valid
    // for the backend that takes them with Accessibility.
    #[test]
    fn every_factory_end_shortcut_is_valid_for_handy_keys() {
        let values = danywhere_core::profiles::ProfileValues::from_settings(
            &danywhere_core::settings::get_default_settings(),
        );
        for end in &values.end_keys {
            assert_eq!(
                super::validate_shortcut_for_implementation(
                    &end.shortcut,
                    super::KeyboardImplementation::HandyKeys,
                ),
                Ok(()),
                "{}",
                end.shortcut
            );
        }
    }

    /// A shortcut action runs on the handy-keys manager thread, which also
    /// serves registrations. Work that registers a shortcut and waits for the
    /// answer must not run on that thread, or it waits for itself: on
    /// 2026-11-15 ⌃⌥A (choose the profile by application) froze every shortcut.
    #[test]
    fn work_that_registers_does_not_wait_for_the_handler_thread() {
        use std::sync::mpsc;
        use std::time::Duration;

        let (command_tx, command_rx) = mpsc::channel::<mpsc::Sender<()>>();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        // The manager thread: one shortcut event, then it serves commands.
        let manager = std::thread::spawn(move || {
            super::off_handler_thread(move || {
                let (reply_tx, reply_rx) = mpsc::channel();
                command_tx.send(reply_tx).expect("manager gone");
                if reply_rx.recv_timeout(Duration::from_secs(5)).is_ok() {
                    let _ = done_tx.send(());
                }
            });
            if let Ok(reply) = command_rx.recv_timeout(Duration::from_secs(8)) {
                let _ = reply.send(());
            }
        });
        let done = done_rx.recv_timeout(Duration::from_secs(4));
        manager.join().expect("manager thread panicked");
        assert!(
            done.is_ok(),
            "the action's registration waited for the handler thread it runs on"
        );
    }

    #[test]
    fn compound_shortcut_keys_parse_on_both_backends() {
        for key in [
            "scrolllock",
            "capslock",
            "numlock",
            "pageup",
            "pagedown",
            "printscreen",
        ] {
            assert!(key.parse::<Shortcut>().is_ok(), "Tauri rejected {key}");
            assert!(key.parse::<Hotkey>().is_ok(), "HandyKeys rejected {key}");
        }
    }

    #[test]
    fn has_a_default_shortcut_to_paste_the_last_transcript() {
        let settings = danywhere_core::settings::get_default_settings();
        let binding = settings
            .bindings
            .get("paste_last_transcript")
            .expect("default binding 'paste_last_transcript'");
        // Must work with both backends, incl. the one used without Accessibility.
        let raw = &binding.current_binding;
        assert_eq!(
            danywhere_core::key_combo::rules::check_for_tauri(raw),
            Ok(())
        );
        assert!(danywhere_core::key_combo::rules::check_for_handy_keys(raw).is_ok());
    }

    /// Older stores get it too: `get_settings` fills in every default binding
    /// a store doesn't have yet.
    #[test]
    fn has_a_default_shortcut_to_switch_profiles_and_none_for_word_lists() {
        let settings = danywhere_core::settings::get_default_settings();
        let binding = settings
            .bindings
            .get("cycle_profile")
            .expect("default binding 'cycle_profile'");
        // Must work with both backends, incl. the one used without Accessibility.
        let raw = &binding.current_binding;
        assert_eq!(
            danywhere_core::key_combo::rules::check_for_tauri(raw),
            Ok(())
        );
        assert!(danywhere_core::key_combo::rules::check_for_handy_keys(raw).is_ok());
        assert!(
            crate::actions::ACTION_MAP.contains_key("cycle_profile"),
            "the shortcut has an action"
        );
        // "Switch Word List" went (`app_keys`).
        assert!(!crate::actions::ACTION_MAP.contains_key("cycle_word_list"));
        assert!(!settings.bindings.contains_key("cycle_word_list"));
    }

    /// DanyWhere: turns choosing the profile by application on and off.
    #[test]
    fn has_a_default_shortcut_to_toggle_choosing_the_profile_by_app() {
        let settings = danywhere_core::settings::get_default_settings();
        let binding = settings
            .bindings
            .get(danywhere_core::app_profiles::TOGGLE_BINDING)
            .expect("default binding 'toggle_profile_auto'");
        #[cfg(target_os = "macos")]
        assert_eq!(binding.default_binding, "ctrl+shift+a");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(binding.default_binding, "alt+shift+a");
        let raw = &binding.current_binding;
        assert_eq!(
            danywhere_core::key_combo::rules::check_for_tauri(raw),
            Ok(())
        );
        assert!(danywhere_core::key_combo::rules::check_for_handy_keys(raw).is_ok());
        assert!(
            crate::actions::ACTION_MAP.contains_key(danywhere_core::app_profiles::TOGGLE_BINDING),
            "the shortcut has an action"
        );
    }

    #[test]
    fn no_two_default_shortcuts_are_the_same() {
        let settings = danywhere_core::settings::get_default_settings();
        let mut seen = std::collections::HashMap::new();
        // Those without a combination share none.
        for binding in settings
            .bindings
            .values()
            .filter(|binding| !binding.default_binding.is_empty())
        {
            if let Some(other) = seen.insert(binding.default_binding.clone(), binding.id.clone()) {
                panic!(
                    "'{}' and '{}' share the default {}",
                    other, binding.id, binding.default_binding
                );
            }
        }
    }

    mod no_accessibility_mode {
        use danywhere_core::accessibility_choice::apply_no_accessibility_mode;
        use danywhere_core::settings::{
            get_default_settings, AppSettings, ClipboardHandling, KeyboardImplementation,
            PasteMethod,
        };

        /// A user coming from the default macOS setup: handy-keys backend,
        /// simulated paste, and a start shortcut and a shortcut only
        /// handy-keys can register.
        fn handy_keys_user() -> AppSettings {
            let mut settings = get_default_settings();
            settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
            settings.paste_method = PasteMethod::CtrlV;
            settings.clipboard_handling = ClipboardHandling::DontModify;
            settings.start_keys[0].shortcut = "fn+space".into();
            settings
                .bindings
                .get_mut("cycle_profile")
                .unwrap()
                .current_binding = "fn+l".into();
            settings
        }

        #[test]
        fn marks_accessibility_as_skipped() {
            let mut settings = handy_keys_user();
            apply_no_accessibility_mode(&mut settings);
            assert!(settings.accessibility_skipped);
        }

        #[test]
        fn delivers_text_via_clipboard_instead_of_simulated_paste() {
            let mut settings = handy_keys_user();
            apply_no_accessibility_mode(&mut settings);
            assert_eq!(settings.paste_method, PasteMethod::None);
            assert_eq!(
                settings.clipboard_handling,
                ClipboardHandling::CopyToClipboard
            );
        }

        #[test]
        fn switches_to_the_shortcut_backend_that_needs_no_event_tap() {
            let mut settings = handy_keys_user();
            apply_no_accessibility_mode(&mut settings);
            assert_eq!(
                settings.keyboard_implementation,
                KeyboardImplementation::Tauri
            );
        }

        #[test]
        fn resets_bindings_the_tauri_backend_cannot_register() {
            let mut settings = handy_keys_user();
            let reset = apply_no_accessibility_mode(&mut settings);
            let defaults = get_default_settings();
            assert_eq!(
                settings.bindings["cycle_profile"].current_binding,
                defaults.bindings["cycle_profile"].current_binding
            );
            assert_eq!(settings.start_keys, defaults.start_keys);
            assert_eq!(
                reset,
                vec!["cycle_profile".to_string(), "start_key:start".to_string()]
            );
        }

        /// The factory ends whose "Append" presses a key need Accessibility
        /// to send it, with the input method too: without it they go, the
        /// others stay in their order.
        fn without_key_presses(
            ends: &[danywhere_core::end_keys::EndKey],
        ) -> Vec<danywhere_core::end_keys::EndKey> {
            ends.iter()
                .filter(|end| {
                    danywhere_core::append_text::for_value(&end.append_text)
                        .keys
                        .is_empty()
                })
                .cloned()
                .collect()
        }

        #[cfg(target_os = "macos")]
        fn ids(ends: &[danywhere_core::end_keys::EndKey]) -> Vec<&str> {
            ends.iter().map(|end| end.id.as_str()).collect()
        }

        #[test]
        fn drops_the_factory_ends_that_press_a_key() {
            let mut settings =
                danywhere_core::end_keys::with_variant_b_keys(get_default_settings());
            let factory = settings.end_keys.clone();
            apply_no_accessibility_mode(&mut settings);
            assert_eq!(settings.end_keys, without_key_presses(&factory));
            #[cfg(target_os = "macos")]
            {
                assert_eq!(
                    ids(&settings.end_keys),
                    [
                        "direct_space",
                        "direct_no_space",
                        "direct_paragraph",
                        "direct_line",
                    ]
                );
                // ↩ and ⇧↩ send (user, 2026-11-26), so without Accessibility
                // they go and plain ↩ ends nothing; ⌥↩ and ⌥⇧↩ stay.
                let shortcuts: Vec<&str> = settings
                    .end_keys
                    .iter()
                    .map(|end| end.shortcut.as_str())
                    .collect();
                assert_eq!(
                    shortcuts,
                    [
                        "ctrl+space",
                        "ctrl+shift+space",
                        "option+return",
                        "option+shift+return",
                    ]
                );
            }
        }

        /// A new installation's one end presses no key and stays
        /// (2026-12-16).
        #[test]
        fn a_new_installations_end_stays() {
            let mut settings = get_default_settings();
            let factory = settings.end_keys.clone();
            apply_no_accessibility_mode(&mut settings);
            assert_eq!(settings.end_keys, factory);
        }

        #[test]
        fn the_factory_ends_left_without_accessibility_suit_its_backend() {
            let mut settings = get_default_settings();
            apply_no_accessibility_mode(&mut settings);
            for end in &settings.end_keys {
                assert_eq!(
                    super::super::validate_shortcut_for_implementation(
                        &end.shortcut,
                        KeyboardImplementation::Tauri,
                    ),
                    Ok(()),
                    "{}",
                    end.shortcut
                );
            }
        }

        /// The names don't make the list the user's: they are written in the
        /// language of the first start, which may not be the one in use
        /// now, and a typed name changes nothing an end does.
        #[test]
        fn drops_them_whatever_the_factory_ends_are_named() {
            let mut settings =
                danywhere_core::end_keys::with_variant_b_keys(get_default_settings());
            for end in settings.end_keys.iter_mut() {
                end.name = format!("Renamed {}", end.id);
            }
            let named = settings.end_keys.clone();
            apply_no_accessibility_mode(&mut settings);
            assert_eq!(settings.end_keys, without_key_presses(&named));
            #[cfg(target_os = "macos")]
            assert_eq!(settings.end_keys.len(), 4);
        }

        #[test]
        fn keeps_a_users_own_end_shortcuts_with_their_key_presses() {
            let mut settings = get_default_settings();
            settings.end_keys[0].append_text = "{Enter}".into();
            let own = settings.end_keys.clone();
            apply_no_accessibility_mode(&mut settings);
            assert_eq!(settings.end_keys, own);
        }

        /// Onboarding's "Continue without Accessibility" writes the values
        /// in use, which go to the defaults (`profile_layers::route_flat`)
        /// and on to every profile that follows them.
        #[test]
        fn the_defaults_and_the_profiles_following_them_lose_them_too() {
            let mut settings =
                danywhere_core::end_keys::with_variant_b_keys(get_default_settings());
            danywhere_core::profiles::ensure_profiles(&mut settings);
            danywhere_core::profiles::duplicate(
                &mut settings,
                danywhere_core::profiles::DEFAULT_PROFILE_ID,
                "Work",
                1_795_500_000_001,
            )
            .expect("duplicated");
            let factory = settings.end_keys.clone();
            apply_no_accessibility_mode(&mut settings);
            danywhere_core::profile_layers::route_flat(&mut settings);
            let expected = without_key_presses(&factory);
            assert_eq!(settings.end_keys, expected);
            assert_eq!(
                settings
                    .default_values
                    .as_ref()
                    .map(|values| &values.end_keys),
                Some(&expected)
            );
            assert_eq!(settings.profiles.len(), 1);
            assert_eq!(settings.profiles[0].values.end_keys, expected);
            #[cfg(target_os = "macos")]
            assert_eq!(expected.len(), 4);
        }

        #[test]
        fn keeps_bindings_the_tauri_backend_can_register() {
            let mut settings = handy_keys_user();
            settings.start_keys[0].shortcut = "ctrl+shift+d".into();
            settings
                .bindings
                .get_mut("cycle_profile")
                .unwrap()
                .current_binding = "ctrl+shift+l".into();
            let reset = apply_no_accessibility_mode(&mut settings);
            assert_eq!(settings.start_keys[0].shortcut, "ctrl+shift+d");
            assert!(reset.is_empty());
        }
    }
}
