//! DanyWhere: the app's side of the managers' ports (layer rework, step
//! 1e-a). The managers hold no `AppHandle`: they get the settings file, the
//! notices, the overlay and the tray, and the post-processing as ports.
//! This module gives them the app's, as types of its own around the handle
//! (a port of the core can't be implemented for `AppHandle` once the core
//! is a crate of its own), and builds their hosts.

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;
use crate::settings_store::AppSettingsFile;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::dictation_context::ContextQuery;
use danywhere_core::events::EventSink;
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::surface::Surface;
use danywhere_core::test_audio::TestAudio;
use danywhere_storage::history::HistoryManager;
use danywhere_transcription::transcription::{TranscriptionHost, TranscriptionManager};
use danywhere_transcription::transcription_jobs::{JobHost, JobPostProcessing};

/// The app's settings file (`settings_store.json`), kept by a manager:
/// [`AppSettingsFile`] only borrows the handle.
impl SettingsFile for AppSide {
    fn read(&self) -> Option<serde_json::Value> {
        AppSettingsFile(&self.0).read()
    }

    fn write(&self, value: serde_json::Value) {
        AppSettingsFile(&self.0).write(value);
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
        // Only a streaming model shows words: the way of every release.
        preview: None,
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

/// The recorder's microphone: the system's, unless this is a test build
/// (Dev, NoAX) started with `DANYWHERE_TEST_AUDIO_FILE`
/// (`danywhere_core::test_audio`).
pub fn microphone(app: &AppHandle) -> danywhere_audio::recorder::OpenRecorder {
    test_audio_microphone(
        &app.config().identifier,
        danywhere_core::env_vars::env_var_os(danywhere_core::test_audio::TEST_AUDIO_FILE_ENV),
    )
    .unwrap_or_else(danywhere_audio::recorder::system_microphone)
}

/// The recorder's microphone in a build with bundle `identifier` while the
/// test switch has `value` (`danywhere_core::test_audio`): `None` for the
/// system's, else the file's (or one that fails every recording).
fn test_audio_microphone(
    identifier: &str,
    value: Option<std::ffi::OsString>,
) -> Option<danywhere_audio::recorder::OpenRecorder> {
    danywhere_audio::test_audio::microphone_for(&TestAudio::choose(identifier, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The release's bundle identifier, as `tauri.conf.json` gives it to the
    /// release build (the test builds get theirs from the sidecar's
    /// `tools/branding/build.sh`).
    fn release_identifier() -> String {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("tauri.conf.json is JSON");
        conf["identifier"]
            .as_str()
            .expect("tauri.conf.json names an identifier")
            .to_string()
    }

    #[test]
    fn the_release_build_ignores_the_test_audio_switch() {
        let identifier = release_identifier();
        assert_eq!(
            TestAudio::choose(&identifier, Some("/tmp/dictation.wav".into())),
            TestAudio::Ignored,
            "{identifier}"
        );
        assert!(
            test_audio_microphone(&identifier, Some("/tmp/dictation.wav".into())).is_none(),
            "the release records from the system's microphone"
        );
    }

    /// The helper of the live preview trial is in no release
    /// (`danywhere_core::live_preview`).
    #[test]
    fn the_release_build_ignores_the_live_preview_switch() {
        use danywhere_core::live_preview::PreviewChoice;
        let identifier = release_identifier();
        assert_eq!(
            PreviewChoice::choose(&identifier, Some("sharplight")),
            PreviewChoice::OwnModel,
            "{identifier}"
        );
    }

    #[test]
    fn dev_and_noax_honour_the_test_audio_switch() {
        for identifier in ["com.pais.handy.dev", "com.pais.handy.noax"] {
            assert!(
                test_audio_microphone(identifier, Some("/tmp/dictation.wav".into())).is_some(),
                "{identifier} doesn't open the microphone"
            );
        }
    }
}
