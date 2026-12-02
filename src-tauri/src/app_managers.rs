//! DanyWhere: the app's side of the managers' ports (layer rework, step
//! 1e-a). The managers hold no `AppHandle`: they get the settings file, the
//! notices, the overlay and the tray, and the post-processing as ports.
//! This module gives them the app's, as types of its own around the handle
//! (a port of the core can't be implemented for `AppHandle` once the core
//! is a crate of its own), and builds their hosts.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;
use crate::settings_store::StoreFile;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::dictation_context::ContextQuery;
use danywhere_core::events::EventSink;
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::surface::Surface;
use danywhere_storage::history::HistoryManager;
use danywhere_transcription::transcription::{TranscriptionHost, TranscriptionManager};
use danywhere_transcription::transcription_jobs::{JobHost, JobPostProcessing};

/// The app's settings file (`settings_store.json`), kept by a manager:
/// [`StoreFile`] only borrows the handle.
impl SettingsFile for AppSide {
    fn read(&self) -> Option<serde_json::Value> {
        StoreFile(&self.0).read()
    }

    fn write(&self, value: serde_json::Value) {
        StoreFile(&self.0).write(value);
    }
}

/// The app's settings file, as the managers keep it.
pub fn settings_file(app: &AppHandle) -> Arc<dyn SettingsFile + Send + Sync> {
    Arc::new(AppSide::of(app))
}

/// The app's notices, as the managers keep them: the store in its state,
/// the frontend and, for a dictation notice, the overlay (every
/// `NoticeStoreHost` is a [`NoticeBoard`]).
pub fn notice_board(app: &AppHandle) -> Arc<dyn NoticeBoard> {
    Arc::new(AppSide::of(app))
}

/// The app's overlay and tray, as the managers keep them: the one place
/// where they get the surface from the handle.
pub fn surface(app: &AppHandle) -> Arc<dyn Surface> {
    Arc::new(AppSide::of(app))
}

/// A job's post-processing with the app's providers and History as context
/// (`actions::process_transcription_output_with`), waited for on the job's
/// thread.
impl JobPostProcessing for AppSide {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        danywhere_core::runtime::block_on(crate::actions::process_transcription_output_with(
            &self.0,
            settings,
            transcription,
            post_process,
            context,
            prompt_ids,
            spoken_instruction,
        ))
    }
}

/// The transcription's host in the app. The microphone is asked through the
/// app's state when the idle watcher looks: it is set up after the
/// transcription manager, and not at all in a headless run.
pub fn transcription_host(app: &AppHandle, paths: &AppPaths) -> TranscriptionHost {
    let recording_app = app.clone();
    TranscriptionHost {
        settings: settings_file(app),
        paths: paths.clone(),
        surface: surface(app),
        notices: notice_board(app),
        is_recording: Arc::new(move || {
            recording_app
                .try_state::<Arc<AudioRecordingManager>>()
                .is_some_and(|recording| recording.is_recording())
        }),
    }
}

/// The background jobs' host in the app: its History and transcription,
/// and `events` for their state.
pub fn job_host(
    app: &AppHandle,
    history: Arc<HistoryManager>,
    transcription: Arc<TranscriptionManager>,
    events: Arc<dyn EventSink>,
) -> JobHost {
    JobHost {
        history,
        transcription,
        settings: settings_file(app),
        events,
        surface: surface(app),
        notices: notice_board(app),
        post_processing: Arc::new(AppSide::of(app)),
    }
}
