//! DanyWhere: the app's side of why a recording shows no words
//! (`danywhere_core::preview_hint`): the start's answer goes to the overlay,
//! and while the hint shows the recording is looked at again, so that it goes
//! once the model comes or a server takes over.

use std::sync::Arc;
use std::time::Duration;

use danywhere_core::preview_hint::{HintTeller, PreviewHint};
use danywhere_core::settings::AppSettings;
use danywhere_core::transcription_coordinator::RecordingPhase;
use danywhere_transcription::transcription::TranscriptionManager;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::app_events::PreviewHintChanged;
use crate::overlay;

/// How often a recording whose overlay says it looks whether it still holds.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// A recording with `settings` begins, before its overlay shows.
pub fn begin(
    app: &AppHandle,
    tm: &Arc<TranscriptionManager>,
    settings: &AppSettings,
    hint: Option<PreviewHint>,
) {
    let Some(teller) = app.try_state::<HintTeller>() else {
        return;
    };
    let Some(recording) = teller.begin(hint, |hint| tell(app, hint)) else {
        return;
    };
    let (app, tm, settings) = (app.clone(), Arc::clone(tm), settings.clone());
    std::thread::spawn(move || loop {
        std::thread::sleep(LOOK_EVERY);
        let holds = tm.preview_hint(&settings).is_some();
        if !app
            .state::<HintTeller>()
            .again(recording, holds, |hint| tell(&app, hint))
        {
            break;
        }
    });
}

/// The coordinator reported `phase`: with the recording's end, however it
/// comes, or a start that failed, the hint goes.
pub fn on_phase(app: &AppHandle, phase: RecordingPhase) {
    if matches!(phase, RecordingPhase::Started | RecordingPhase::Locked) {
        return;
    }
    if let Some(teller) = app.try_state::<HintTeller>() {
        teller.end(|hint| tell(app, hint));
    }
}

/// What the overlay says of the recording; `None`: nothing any more, and
/// its window shrinks again. Told before the recording's overlay shows, the
/// window has the room from the start, so nothing moves while one begins to
/// speak.
fn tell(app: &AppHandle, hint: Option<PreviewHint>) {
    if !overlay::preview_hint::keep_room(hint.is_some(), || overlay::overlay_shows(app)) {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        overlay::resize_for_hint_on_main(&handle);
        if let Err(e) = (PreviewHintChanged { hint }).emit(&handle) {
            log::debug!("Failed to send PreviewHintChanged: {e}");
        }
    });
}
