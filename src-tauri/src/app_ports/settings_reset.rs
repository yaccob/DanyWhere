//! DanyWhere: "Reset All Settings" and their restore as the app runs them
//! (`danywhere_core::settings::reset`): the backup beside the settings
//! file, the wait for a dictation under way through the update's gate,
//! held as `StartsHolder::Reset`, and the restart after it, on every
//! system the update's (`update_install::restart_app`).

use std::sync::Arc;

use danywhere_core::settings::reset::{self, Reset, ResetFailure};
use danywhere_core::transcription_coordinator::{StartsHolder, TranscriptionCoordinator};
use danywhere_core::updates::install::{AppWork, DictationGate, StartsGate};
use danywhere_transcription::transcription_jobs::TranscriptionJobManager;
use tauri::{AppHandle, Manager};

use crate::settings_store::{reset_backup, AppSettingsFile};

/// The gate of the dictations, the work beside them and History's jobs,
/// holding new starts as the reset.
fn gate(app: &AppHandle) -> Box<dyn StartsGate> {
    let board = app.state::<TranscriptionCoordinator>().phase_board();
    let work = app.state::<AppWork>().inner().clone();
    let jobs: Option<Arc<TranscriptionJobManager>> = app
        .try_state::<Arc<TranscriptionJobManager>>()
        .map(|jobs| jobs.inner().clone());
    Box::new(
        DictationGate::new(board, work, move || {
            jobs.as_ref().is_some_and(|jobs| jobs.at_work())
        })
        .held_as(StartsHolder::Reset),
    )
}

/// Whether a sign-in to the server at `address` is kept, which neither a
/// reset nor a restore ends.
fn signed_in(app: &AppHandle, address: &str) -> bool {
    crate::server_signin::app::sign_ins(app).is_ok_and(|sign_ins| sign_ins.is_signed_in_to(address))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as i64)
        .unwrap_or(0)
}

/// Resets every setting once a dictation under way ended, then starts
/// DanyWhere again, whose first setup begins.
pub(crate) fn reset_and_restart(app: &AppHandle) -> Result<Reset, ResetFailure> {
    let done = reset::reset_when_idle(
        gate(app).as_ref(),
        &AppSettingsFile(app),
        &reset_backup(app),
        now_ms,
        &|server| signed_in(app, server),
        &std::thread::sleep,
    )?;
    crate::app_ports::update_install::restart_app(app);
    Ok(done)
}

/// Brings back the settings of before the reset once a dictation under
/// way ended, then starts DanyWhere again.
pub(crate) fn restore_and_restart(app: &AppHandle) -> Result<(), ResetFailure> {
    reset::restore_when_idle(
        gate(app).as_ref(),
        &AppSettingsFile(app),
        &reset_backup(app),
        &|server| signed_in(app, server),
        &std::thread::sleep,
    )?;
    crate::app_ports::update_install::restart_app(app);
    Ok(())
}

/// When the backup a restore brings back was made, where there is one.
pub(crate) fn backup_made_at(app: &AppHandle) -> Option<i64> {
    reset::backup_made_at(&reset_backup(app))
}

/// Removes the backup at the person's word.
pub(crate) fn delete_backup(app: &AppHandle) -> Result<(), String> {
    reset::delete_backup(&reset_backup(app))
}
