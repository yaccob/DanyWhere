//! DanyWhere: the app's side of delivering a dictation (strand W4c,
//! 2026-12-02): the last transcript from the History, the clipboard, the
//! sounds and the overlay through the running app. What goes where is
//! decided in the core (`delivery`); this carries it out.

use std::sync::Arc;

use danywhere_platform::clipboard_copy::{copy_now, Copied, Copies};
use log::{error, info};
use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;
use crate::app_surface::SurfaceExt;
use crate::settings_store::get_settings;
use danywhere_audio::audio_feedback::play_feedback_sound;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::append_text::AppendKey;
use danywhere_core::delivery::{
    clipboard_notice_duration, paste_last, sound_after_dictation, text_to_copy, DictationEnd,
    DictationNotice, PasteLastPorts, INSERT_SERVICE_AVAILABLE,
};
use danywhere_core::end_keys::EndKey;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::insertion::{InputMethod, PasteOutcome};
use danywhere_core::profile_redo::ForInsert;
use danywhere_core::profiles::ProfileValues;
use danywhere_core::settings::AppSettings;
use danywhere_core::sound_type::SoundType;
use danywhere_transcription::transcription::TranscriptionManager;

/// The clipboard sound if `sound` and the "on the clipboard" notice if
/// `notice` once a text is on the clipboard, both as the stored settings
/// with `values` in them say (`app_profiles::with_values`); without
/// `values` the sound follows the dictation in progress, if any
/// (`app_profiles::CurrentDictation`).
fn clipboard_feedback(app: &AppHandle, values: Option<ProfileValues>, sound: bool, notice: bool) {
    let stored = get_settings(app);
    let settings = danywhere_core::app_profiles::with_values(&stored, values.as_ref());
    if sound {
        match values {
            Some(_) => {
                play_feedback_sound(&app.state::<AppPaths>(), &settings, SoundType::Clipboard)
            }
            // The dictation in progress, if any.
            None => play_feedback_sound(
                &app.state::<AppPaths>(),
                &app.state::<danywhere_core::app_profiles::CurrentDictation>()
                    .settings(&stored),
                SoundType::Clipboard,
            ),
        }
    }
    if notice {
        if let Some(duration) = clipboard_notice_duration(&settings) {
            app.show_clipboard_notice(duration);
        }
    }
}

/// Puts `text` on the clipboard as the person asked for, without waiting:
/// on the copies' thread, once no paste is under way
/// (`clipboard_copy::Copies`); with the clipboard sound and the "on the
/// clipboard" notice if `feedback`, and `written`, once it is there. `what`
/// names the text in the log.
fn copy_for_person(
    app: &AppHandle,
    text: String,
    feedback: bool,
    what: &'static str,
    written: impl FnOnce(&AppHandle) + Send + 'static,
) {
    let Some(copies) = app.try_state::<Copies>() else {
        error!("Can't copy {what}: the copies aren't started");
        return;
    };
    // DanyWhere starts again (an update, a package replaced on disk) or
    // quits: the copy would go down with it.
    let board = app
        .try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
        .map(|coordinator| coordinator.phase_board());
    let held = || board.as_ref().is_some_and(|board| board.starts_held());
    let teller = app.clone();
    let app = app.clone();
    let queued = copies.copy_unless_held(text, held, move |copied| match copied {
        Ok(Copied::Written) => {
            info!("Put {what} on the clipboard.");
            written(&app);
            // The copy may have waited for a paste: a recording that began
            // meanwhile has the overlay and the microphone.
            if feedback && !app.dictation_in_progress() {
                clipboard_feedback(&app, None, true, true);
            }
        }
        Ok(Copied::NothingToCopy) => info!("{what} is empty; the clipboard stays as it is."),
        Ok(Copied::Superseded) => {
            info!("Something newer was copied; {what} wasn't put on the clipboard.")
        }
        Err(err) => error!("Failed to put {what} on the clipboard: {err}"),
    });
    if !queued {
        danywhere_core::notices::raise(
            &crate::app_ports::AppSide::of(&teller),
            danywhere_core::notices::Notice::new(
                danywhere_core::notices::NoticeCode::RestartingForUpdate,
                danywhere_core::notices::NoticeSource::Dictation,
            ),
        );
    }
}

/// DanyWhere: puts the most recent completed transcript on the clipboard,
/// for "End Without Inserting" outside a dictation. History is read on a
/// thread of its own: the caller is handy-keys' thread or the shortcuts',
/// and SQLite waits up to five seconds for a locked database.
pub fn copy_last_transcript_now(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("copy-last".into())
        .spawn(move || {
            if let Some(last) = crate::last_dictation::latest_dictation(&app) {
                let (entry, text, pieces_in) = (last.entry, last.text, last.pieces_in);
                let ended_with = crate::app_ports::dictation_state(&app)
                    .last_dictation()
                    .made_with(entry.id)
                    .map(|made| made.end);
                // DanyWhere: its text pieces are disabled once it is there,
                // where they stand in it.
                let entry_id = entry.id;
                copy_for_person(
                    &app,
                    text_to_copy(text, &get_settings(&app), ended_with.as_ref()),
                    true,
                    "the last transcript",
                    move |app| {
                        if pieces_in {
                            crate::last_dictation::text_went_in(app, entry_id);
                        }
                    },
                );
            }
        });
    if let Err(err) = spawned {
        error!("Failed to start the thread that copies the last transcript: {err:?}");
    }
}

/// The recording session of the dictation that made entry `entry_id`,
/// where it is the last dictation (`MadeWith::session`): a redo of it
/// counts its audio for that dictation alone
/// (`TranscriptionManager::runs_of_redone`).
pub fn session_of_entry(app: &AppHandle, entry_id: i64) -> Option<u64> {
    crate::app_ports::dictation_state(app)
        .last_dictation()
        .made_with(entry_id)
        .and_then(|made| made.session)
}

/// [`PasteLastPorts`] of the running app.
pub struct AppPasteLast {
    app: AppHandle,
}

impl PasteLastPorts for AppPasteLast {
    fn settings(&self) -> AppSettings {
        get_settings(&self.app)
    }

    fn text_went_in(&self, entry_id: i64) {
        crate::last_dictation::text_went_in(&self.app, entry_id);
    }

    fn dictation_values(&self) -> Option<ProfileValues> {
        self.app
            .state::<danywhere_core::app_profiles::CurrentDictation>()
            .values()
    }

    fn for_app_in_front(&self, entry: &HistoryEntry) -> Option<ForInsert> {
        let transcription = self.app.state::<Arc<TranscriptionManager>>();
        // Its audio is the entry's dictation's, not one that runs now.
        let _runs = transcription.runs_of_redone(session_of_entry(&self.app, entry.id));
        danywhere_core::profile_redo::for_insert_outside_dictation(&AppSide::of(&self.app), entry)
    }

    fn ended_with(&self, entry_id: i64) -> Option<EndKey> {
        crate::app_ports::dictation_state(&self.app)
            .last_dictation()
            .made_with(entry_id)
            .map(|made| made.end)
    }

    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, String> {
        danywhere_platform::utils::paste_with_values(
            text,
            crate::app_ports::platform::host(&self.app),
            values,
            append_text,
            // Nobody's step: "Paste Last Transcript" holds no keys.
            &|_| {},
        )
        .map_err(|error| error.message)
    }

    fn put_on_clipboard(&self, text: String) -> Result<bool, String> {
        // On the thread "paste-last": waits for a paste under way.
        let host = crate::app_ports::platform::host(&self.app);
        Ok(copy_now(&host, &text)? == Copied::Written)
    }

    fn clipboard_feedback(&self, values: Option<ProfileValues>, sound: bool, notice: bool) {
        clipboard_feedback(&self.app, values, sound, notice);
    }

    fn dictating(&self) -> bool {
        self.app.dictation_in_progress()
    }

    fn input_method(&self) -> Arc<dyn InputMethod> {
        danywhere_platform::input_method::current()
    }

    fn key_window(&self) -> Option<danywhere_core::own_keys::FrontWindow> {
        danywhere_platform::own_keys_out::front_window()
    }

    fn press_keys(
        &self,
        keys: Vec<AppendKey>,
        window: Option<danywhere_core::own_keys::FrontWindow>,
    ) -> Result<(), String> {
        danywhere_platform::clipboard::press_keys(
            &crate::app_ports::platform::host(&self.app),
            keys,
            window,
            danywhere_core::own_keys::After::Text,
            &|_| {},
        )
    }
}

/// Delivers the most recent completed transcript (the post-processed text if
/// there is one) as [`paste_last`] says, on a thread of its own: a paste
/// sleeps between steps and must not run on the main thread (see
/// `clipboard::paste`), and reading History may wait for a locked database,
/// which handy-keys' thread, the caller, must not.
pub fn deliver_last_transcript(app: &AppHandle) {
    // DanyWhere: counted as work an update's restart waits for; while one
    // holds work off, nothing is pasted, and the notice says why.
    let work = match app.try_state::<danywhere_core::updates::install::AppWork>() {
        Some(work) => match work.begin() {
            Some(guard) => Some(guard),
            None => {
                info!("Paste Last Transcript: not now, an update is being installed");
                danywhere_core::notices::raise(
                    &AppSide::of(app),
                    danywhere_core::notices::Notice::new(
                        danywhere_core::notices::NoticeCode::RestartingForUpdate,
                        danywhere_core::notices::NoticeSource::Dictation,
                    ),
                );
                return;
            }
        },
        None => None,
    };
    let ports = AppPasteLast { app: app.clone() };
    let spawned = std::thread::Builder::new()
        .name("paste-last".into())
        .spawn(move || {
            let _work = work;
            let Some(last) = crate::last_dictation::latest_dictation(&ports.app) else {
                return;
            };
            paste_last(
                &ports,
                &last.entry,
                danywhere_core::history_versions::EntryText {
                    text: last.text,
                    pieces_in: last.pieces_in,
                },
            );
        });
    if let Err(err) = spawned {
        error!("Failed to start the paste thread: {:?}", err);
    }
}

/// Plays the sound that ends a dictation (`sound_after_dictation`), as its
/// `settings` (its profile's values over the stored ones) say. Call once
/// the dictation's text is where it goes, after post-processing.
pub fn play_sound_after_dictation(app: &AppHandle, settings: &AppSettings, end: DictationEnd) {
    match sound_after_dictation(settings, INSERT_SERVICE_AVAILABLE, end) {
        Some(SoundType::Done) => {
            info!("Dictation done; playing the done sound.");
            play_feedback_sound(&app.state::<AppPaths>(), settings, SoundType::Done);
        }
        Some(sound) => {
            info!("Dictation waits for the user; playing the waiting sound.");
            play_feedback_sound(&app.state::<AppPaths>(), settings, sound);
        }
        None => {}
    }
}

/// Ends the overlay after a finished dictation as `after` says
/// ([`danywhere_core::delivery::overlay_after_dictation`]), letting a live
/// text that was just complete stay a moment
/// ([`danywhere_core::live_text_end`]).
pub fn finish_overlay_after_dictation(
    app: &AppHandle,
    after: Option<(DictationNotice, std::time::Duration)>,
) {
    let linger = crate::app_ports::dictation_state(app)
        .text_on_screen()
        .hide_after(std::time::Instant::now());
    danywhere_core::live_text_end::close_after_dictation(&AppSide::of(app), after, linger, || {
        danywhere_platform::insert_service::current_shortcut(&AppSide::of(app))
    });
}

#[cfg(test)]
mod tests {
    use danywhere_core::delivery::INSERT_SERVICE_AVAILABLE;

    #[test]
    fn the_insert_service_is_offered_on_macos_only() {
        // The core reads the platform without `cfg` (`KeyPlatform`); the
        // build's own answer must be the same.
        assert_eq!(INSERT_SERVICE_AVAILABLE, cfg!(target_os = "macos"));
    }
}
