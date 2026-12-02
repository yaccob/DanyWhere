//! DanyWhere: the app's side of the managers' ports (layer rework, step
//! 1e-a). The managers hold no `AppHandle`: they get the settings file, the
//! notices, the overlay and the tray, and the post-processing as ports.
//! This module gives them the app's, as types of its own around the handle
//! (a port of the core can't be implemented for `AppHandle` once the core
//! is a crate of its own), and builds their hosts.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::app_paths::AppPaths;
use crate::dictation_context::ContextQuery;
use crate::events::EventSink;
use crate::managers::audio::AudioRecordingManager;
use crate::managers::history::HistoryManager;
use crate::managers::transcription::{TranscriptionHost, TranscriptionManager};
use crate::managers::transcription_jobs::{JobHost, JobPostProcessing};
use crate::notice_board::NoticeBoard;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::post_processing::ProcessedTranscription;
use crate::settings::{AppSettings, SettingsFile};
use crate::settings_store::StoreFile;
use crate::surface::Surface;

/// The app's settings file (`settings_store.json`), kept by a manager:
/// [`StoreFile`] only borrows the handle.
pub struct AppSettingsFile(AppHandle);

impl SettingsFile for AppSettingsFile {
    fn read(&self) -> Option<serde_json::Value> {
        StoreFile(&self.0).read()
    }

    fn write(&self, value: serde_json::Value) {
        StoreFile(&self.0).write(value);
    }
}

/// The app's settings file, as the managers keep it.
pub fn settings_file(app: &AppHandle) -> Arc<dyn SettingsFile + Send + Sync> {
    Arc::new(AppSettingsFile(app.clone()))
}

/// The app's notices: the store in its state, the frontend and, for a
/// dictation notice, the overlay (`notices::raise` and its siblings).
pub struct AppNotices(AppHandle);

impl NoticeBoard for AppNotices {
    fn raise(&self, notice: Notice) {
        notices::raise(&self.0, notice);
    }

    fn raise_without_overlay(&self, notice: Notice) {
        notices::raise_without_overlay(&self.0, notice);
    }

    fn clear_matching(&self, source: NoticeSource, code: Option<NoticeCode>) {
        notices::clear_matching(&self.0, source, code);
    }
}

/// The app's notices, as the managers keep them.
pub fn notice_board(app: &AppHandle) -> Arc<dyn NoticeBoard> {
    Arc::new(AppNotices(app.clone()))
}

/// The app's overlay and tray, as the managers keep them: the one place
/// where they get the surface from the handle.
pub fn surface(app: &AppHandle) -> Arc<dyn Surface> {
    Arc::new(app.clone())
}

/// A job's post-processing with the app's providers and History as context
/// (`actions::process_transcription_output_with`), waited for on the job's
/// thread.
pub struct AppJobPostProcessing(AppHandle);

impl JobPostProcessing for AppJobPostProcessing {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        crate::runtime::block_on(crate::actions::process_transcription_output_with(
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
        post_processing: Arc::new(AppJobPostProcessing(app.clone())),
    }
}
