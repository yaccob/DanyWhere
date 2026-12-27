//! DanyWhere: the app's side of the keys another app holds
//! (`danywhere_core::key_lock`): what the Secure Input monitor and, on
//! Windows, a look at the window in front report goes to the core's
//! [`Teller`], and what that says goes to the overlay; the bar over the
//! windows' pages is the core's [`Bar`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use danywhere_core::events::{CoreEvent, SecureInputStatus};
use danywhere_core::key_lock::bar::{Bar, KeyLockBar};
use danywhere_core::key_lock::{KeyLock, KeyLockHint, Teller, SHOWN_FOR};
use danywhere_core::transcription_coordinator::RecordingPhase;
use danywhere_platform::utils::{elevated_windows_take_keys, foreground_window_takes_keys};
use tauri::{AppHandle, Manager};

use crate::app_events::EventSinkExt;

/// How often a recording looks whether the window in front takes the keys.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// What the overlay and the windows' bar say of it, in the app's state from
/// the start.
#[derive(Default)]
pub struct KeyLockNotices {
    teller: Mutex<Teller>,
    /// The one bar of both windows, closed or not.
    bar: Mutex<Bar>,
    /// Counts the recordings' begins and ends, so that a look at the window
    /// in front ends with its recording.
    recordings: AtomicU64,
}

/// The lock as the shortcuts that apply now feel it, those the Secure Input
/// fallback registers (`profile_sync::locked_keys`), `stopped` being the
/// binding ids that don't get through.
fn lock_now(app: &AppHandle, stopped: &[String], holder: Option<&str>) -> KeyLock {
    let settings = crate::settings_store::get_settings(app);
    let (now, layer, _) = super::held_key::keys_and_layer(app, &settings);
    let locked = crate::shortcut::profile_sync::locked_keys(
        &now,
        &layer,
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
        &crate::shortcut::profile_sync::kept_workflows(app),
    );
    locked.lock(stopped, holder)
}

/// The lock at `status` for the windows and the tray: with the shortcuts
/// that still work but react to both sides.
fn lock_at(app: &AppHandle, status: &SecureInputStatus) -> KeyLock {
    let stopped = [
        status.uncovered_bindings.as_slice(),
        status.degraded_bindings.as_slice(),
    ]
    .concat();
    lock_now(app, &stopped, status.culprit_name.as_deref())
}

/// The combinations the tray's line names, as stored.
pub fn stopped_keys(app: &AppHandle) -> Vec<String> {
    lock_at(app, &super::secure_input::status(app)).keys()
}

/// What the bar over a window's pages says now, asked by the window that
/// shows it.
pub fn bar(app: &AppHandle) -> Option<KeyLockBar> {
    let status = super::secure_input::status(app);
    let lock = lock_at(app, &status);
    with_bar(app, |bar| bar.now(&status, lock)).flatten()
}

/// The person closed the bar in one window; every window asks again.
pub fn close_bar(app: &AppHandle) {
    with_bar(app, Bar::close);
    ask_again(app);
}

/// A shortcut couldn't be recorded, which the bar says; every window asks.
pub fn recorder_refused(app: &AppHandle) {
    with_bar(app, Bar::refused);
    ask_again(app);
}

fn ask_again(app: &AppHandle) {
    app.send(CoreEvent::SecureInput(super::secure_input::status(app)));
}

fn with_bar<T>(app: &AppHandle, ask: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    let notices = app.try_state::<KeyLockNotices>()?;
    let mut bar = notices.bar.lock().unwrap_or_else(PoisonError::into_inner);
    Some(ask(&mut bar))
}

/// The Secure Input monitor's `status` changed, with a recording running or
/// not.
pub fn keys_changed(app: &AppHandle, status: &SecureInputStatus, recording: bool) {
    with_bar(app, |bar| bar.follow(status));
    let lock = lock_now(
        app,
        &status.uncovered_bindings,
        status.culprit_name.as_deref(),
    )
    .felt();
    tell(app, |teller, now| {
        teller.keys(status.sustained, lock, recording, now)
    });
}

/// The coordinator reported `phase`: while a recording runs on a system
/// where a window in front can take every key, it is looked at.
pub fn on_phase(app: &AppHandle, phase: RecordingPhase) {
    if !elevated_windows_take_keys()
        || matches!(phase, RecordingPhase::Locked | RecordingPhase::StartFailed)
    {
        return;
    }
    let Some(notices) = app.try_state::<KeyLockNotices>() else {
        return;
    };
    let recording = notices.recordings.fetch_add(1, Ordering::SeqCst) + 1;
    if phase != RecordingPhase::Started {
        tell(app, |teller, now| teller.elevated(false, now));
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || loop {
        let elevated = foreground_window_takes_keys();
        let runs = tell(&app, |teller, now| {
            // Asked under the teller's lock, so that a look that ends late
            // says nothing after its recording's end.
            let runs = app
                .state::<KeyLockNotices>()
                .recordings
                .load(Ordering::SeqCst)
                == recording;
            runs.then(|| teller.elevated(elevated, now)).flatten()
        });
        if !runs.is_some_and(|last| last == recording) {
            break;
        }
        std::thread::sleep(LOOK_EVERY);
    });
}

/// Asks the teller, shows what changed, and returns the count of
/// recordings. The teller stays locked until the overlay has it, so that
/// two changes arrive in their order.
fn tell(
    app: &AppHandle,
    ask: impl FnOnce(&mut Teller, Instant) -> Option<Option<KeyLockHint>>,
) -> Option<u64> {
    let notices = app.try_state::<KeyLockNotices>()?;
    let mut teller = notices
        .teller
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(hint) = ask(&mut teller, Instant::now()) {
        let for_a_moment = matches!(hint, Some(KeyLockHint::ForAMoment(_)));
        crate::overlay::set_key_lock_hint(app, hint);
        if for_a_moment {
            ask_again_later(app.clone());
        }
    }
    Some(notices.recordings.load(Ordering::SeqCst))
}

/// Takes a hint that shows for a moment away once its time is over.
fn ask_again_later(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(SHOWN_FOR);
        tell(&app, |teller, now| teller.again(now));
    });
}
