//! DanyWhere: the app's side of the managers' ports (layer rework, step
//! 1e-a). The managers hold no `AppHandle`: they get the settings file, the
//! notices, the overlay and the tray, and the post-processing as ports.
//! This module gives them the app's, as types of its own around the handle
//! (a port of the core can't be implemented for `AppHandle` once the core
//! is a crate of its own), and builds their hosts.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;
use crate::settings_store::AppSettingsFile;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::dictation_context::ContextQuery;
use danywhere_core::events::EventSink;
use danywhere_core::live_preview::{
    ModelPreview, PreviewEngine, PreviewHost, LIVE_HOST, LIVE_HOST_ENV, PREVIEW_MODEL_ID,
};
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::surface::Surface;
use danywhere_core::test_audio::TestAudio;
use danywhere_storage::history::HistoryManager;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::speech_host::HostEngine;
use danywhere_transcription::speech_prepare::{Background, HelperJob, Item, Place, Timing};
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
        // Only a streaming model shows words. The windowed app adds the
        // preview's model ([`live_preview`]); a headless run has no overlay.
        preview: None,
        // Sharplight's recognition of whole recordings is not wired yet.
        recognition: None,
    }
}

/// Where the live preview's helper may be on `os`, in the order DanyWhere
/// looks: [`LIVE_HOST_ENV`] (`env`, for trying one in Dev), then inside the
/// app (the folder `danywhere-live-host` among the app's resources,
/// `bundled`, as `AppPaths::resource` resolves it: macOS
/// `Contents/Resources/`, Windows the program's folder, Linux
/// `/usr/lib/DanyWhere/`), beside the local model's helper
/// (`local_llm::engine::sharplight_locations`). A folder of its own: the two
/// helpers carry different Sharplight versions, each with its own shader
/// compiler library of the same name.
pub fn live_host_locations(os: &str, env: Option<PathBuf>, bundled: Option<&Path>) -> Vec<PathBuf> {
    let file = if os == "windows" {
        format!("{LIVE_HOST}.exe")
    } else {
        LIVE_HOST.to_string()
    };
    let mut places: Vec<PathBuf> = env
        .filter(|path| !path.as_os_str().is_empty())
        .into_iter()
        .collect();
    if let Some(bundled) = bundled {
        places.push(bundled.join(file));
    }
    places
}

/// The marker's name of the preview's model among the helper's
/// preparations (`speech_prepare::marker_path`).
const PREVIEW_PREPARED: &str = "live-preview";

/// The preview's model on disk, looked up each time: it may be downloaded
/// or deleted meanwhile.
fn preview_model(models: &ModelManager) -> Option<PathBuf> {
    models
        .get_model_path(PREVIEW_MODEL_ID)
        .ok()
        .filter(|path| path.is_file())
}

/// What the preview's model needs of this computer and this app
/// (`danywhere_core::live_preview::PreviewHost`).
struct AppPreviewHost {
    /// This computer runs a Sharplight helper at all
    /// (`local_llm::engine::runs_here`: no Intel Mac, an x86_64 processor
    /// with the instructions the helpers are built for).
    runs_here: bool,
    /// The helper found at startup, if this build has one.
    helper: Option<PathBuf>,
    models: Arc<ModelManager>,
    /// Where the helper prepares: `None` in a build without the helper.
    place: Option<Place>,
    /// The background preparation, once the app has started it.
    background: Arc<OnceLock<Background>>,
}

impl PreviewHost for AppPreviewHost {
    fn runs_here(&self) -> bool {
        self.runs_here
    }

    fn has_helper(&self) -> bool {
        self.helper.is_some()
    }

    fn model(&self) -> Option<PathBuf> {
        preview_model(&self.models)
    }

    fn prepared(&self, model: &Path) -> bool {
        // What can't be told is not held back: the helper then prepares at
        // its first load, and that dictation's words show late.
        let due = self
            .place
            .as_ref()
            .and_then(|place| place.due(PREVIEW_PREPARED, model))
            .unwrap_or(false);
        if due {
            if let Some(background) = self.background.get() {
                // A preparation that keeps failing holds nothing back: the
                // helper then gets its chance at a dictation, and shows
                // there whether it can run.
                if background.gave_up() {
                    return true;
                }
                // Whoever asks while it is due sets the preparation going;
                // the worker runs it only while a setting has the preview
                // on.
                background.nudge();
            }
        }
        !due
    }
}

/// The background preparation of the preview's helper
/// (`danywhere_transcription::speech_prepare`), to be started once the app
/// can say whether a recording runs.
pub struct LivePreviewPreparation {
    place: Option<Place>,
    models: Arc<ModelManager>,
    background: Arc<OnceLock<Background>>,
}

impl LivePreviewPreparation {
    /// Starts it. Nothing is prepared while `busy` says a recording runs,
    /// nor while `wanted` says no setting has the preview on. A build
    /// without the helper has nothing to prepare.
    pub fn start(
        self,
        busy: impl Fn() -> bool + Send + Sync + 'static,
        wanted: impl Fn() -> bool + Send + Sync + 'static,
    ) {
        let Some(place) = self.place else {
            return;
        };
        let models = self.models;
        let job = HelperJob {
            place,
            busy: Box::new(busy),
            // One entry per model the helper is used for.
            items: vec![Item {
                key: PREVIEW_PREPARED,
                model: Box::new(move || preview_model(&models)),
                wanted: Box::new(wanted),
            }],
        };
        let background = Background::start(Arc::new(job), Timing::APP);
        // For a setting that is on when the app starts.
        background.nudge();
        let _ = self.background.set(background);
    }
}

/// The preview that shows a dictation's words beside its model
/// (`danywhere_core::live_preview`): the catalog's streaming model in the
/// helper `danywhere-live-host`. Always there, so that it can say why it
/// can't run (no helper in this build, the model not downloaded, …);
/// nothing starts before a dictation with the setting on. With it comes the
/// helper's background preparation, which the app starts later.
pub fn live_preview(
    paths: &AppPaths,
    models: &Arc<ModelManager>,
) -> (Arc<dyn PreviewEngine>, LivePreviewPreparation) {
    use danywhere_core::env_vars::env_var_os;
    let bundled = paths.resource(LIVE_HOST).ok();
    let places = live_host_locations(
        std::env::consts::OS,
        env_var_os(LIVE_HOST_ENV).map(PathBuf::from),
        bundled.as_deref(),
    );
    let helper = places.iter().find(|place| place.is_file()).cloned();
    match &helper {
        Some(helper) => log::info!("Live preview: its helper is {}", helper.display()),
        None => log::info!(
            "Live preview: this build has no helper (looked at {places:?}); only a streaming \
             model shows words"
        ),
    }
    // Its Sharplight's folder, apart from the local model's helper: the two
    // carry different Sharplight versions.
    let home = paths
        .data_dir()
        .ok()
        .map(|data| data.join("sharplight-speech"));
    let runs_here = crate::local_llm::engine::runs_here();
    let place = helper
        .clone()
        .zip(home.clone())
        .filter(|_| runs_here)
        .map(|(helper, home)| Place {
            helper,
            home,
            system: crate::local_llm::prepare::os_build(),
        });
    let background = Arc::new(OnceLock::new());
    let engine = Arc::new(HostEngine::new(helper.clone().unwrap_or_default(), home));
    let preview = Arc::new(ModelPreview::new(
        engine,
        Arc::new(AppPreviewHost {
            runs_here,
            helper,
            models: Arc::clone(models),
            place: place.clone(),
            background: Arc::clone(&background),
        }),
    ));
    let preparation = LivePreviewPreparation {
        place,
        models: Arc::clone(models),
        background,
    };
    (preview, preparation)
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

    // The live preview's helper (`danywhere_core::live_preview`).

    #[test]
    fn the_live_host_is_looked_for_in_the_environment_then_in_its_folder_inside_the_app() {
        let env = PathBuf::from("/tmp/try/danywhere-live-host");
        let bundled =
            Path::new("/Applications/DanyWhere.app/Contents/Resources/danywhere-live-host");
        assert_eq!(
            live_host_locations("macos", Some(env.clone()), Some(bundled)),
            vec![env, bundled.join("danywhere-live-host")]
        );
    }

    #[test]
    fn on_windows_the_live_host_is_an_exe() {
        let bundled = Path::new("C:/Program Files/DanyWhere/danywhere-live-host");
        assert_eq!(
            live_host_locations("windows", None, Some(bundled)),
            vec![bundled.join("danywhere-live-host.exe")]
        );
        assert_eq!(
            live_host_locations(
                "linux",
                None,
                Some(Path::new("/usr/lib/DanyWhere/danywhere-live-host"))
            ),
            vec![PathBuf::from(
                "/usr/lib/DanyWhere/danywhere-live-host/danywhere-live-host"
            )]
        );
    }

    #[test]
    fn an_empty_variable_names_no_live_host_and_a_build_without_resources_has_none() {
        assert_eq!(
            live_host_locations("macos", Some(PathBuf::new()), None),
            Vec::<PathBuf>::new()
        );
        // The variable alone is enough: a helper tried in Dev.
        assert_eq!(
            live_host_locations("macos", Some(PathBuf::from("/tmp/h")), None),
            vec![PathBuf::from("/tmp/h")]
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
