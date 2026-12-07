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
use danywhere_core::recognition::{Computer, RecognitionHost, SharplightRecognition};
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::speech_server::{PreviewThroughServer, ServerRecognition};
use danywhere_core::surface::Surface;
use danywhere_core::test_audio::TestAudio;
use danywhere_storage::history::HistoryManager;
use danywhere_transcription::model::ModelManager;
use danywhere_transcription::server_client::{ServerClient, TcpDial};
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
/// transcription manager, and not at all in a headless run. `speech` is the
/// helper Sharplight recognizes whole recordings in, in a headless run too.
pub fn transcription_host(
    app: &AppHandle,
    paths: &AppPaths,
    speech: &SpeechHelper,
) -> TranscriptionHost {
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
        // Always there, so that it can say why Sharplight doesn't take a
        // model (no helper in this build, not prepared, …); nothing starts
        // before a model the rule names is loaded with the setting on.
        recognition: Some(sharplight_recognition(speech)),
        // The windowed app adds its link to a DanyWhere server
        // ([`server_recognition`]); a run without a window is this
        // computer's.
        server: None,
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

/// The helper `danywhere-live-host` on this computer, for both of its uses:
/// the preview beside a dictation's model ([`live_preview`]) and the
/// recognition of whole recordings ([`sharplight_recognition`]). Each use
/// has a process of its own; they share the program, its Sharplight folder
/// and its preparation in the background.
#[derive(Clone)]
pub struct SpeechHelper {
    /// This computer runs a Sharplight helper at all
    /// (`local_llm::engine::runs_here`: no Intel Mac, an x86_64 processor
    /// with the instructions the helpers are built for).
    runs_here: bool,
    /// The helper found at startup, if this build has one.
    helper: Option<PathBuf>,
    /// Its Sharplight's folder, apart from the local model's helper: the two
    /// carry different Sharplight versions.
    home: Option<PathBuf>,
    /// Where the helper prepares: `None` in a build without the helper, or
    /// on a computer that doesn't run it.
    place: Option<Place>,
    /// The background preparation, once the app has started it; never in a
    /// headless run.
    background: Arc<OnceLock<Background>>,
}

impl SpeechHelper {
    /// Says that a setting which uses the helper went on: what it needs
    /// prepared is prepared now, not at the next dictation. Costs nothing
    /// when everything is.
    pub fn nudge(&self) {
        if let Some(background) = self.background.get() {
            background.nudge();
        }
    }
}

/// Looks for the helper ([`live_host_locations`]) and says in the log what
/// it found.
pub fn speech_helper(paths: &AppPaths) -> SpeechHelper {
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
    SpeechHelper {
        runs_here,
        helper,
        home,
        place,
        background: Arc::new(OnceLock::new()),
    }
}

/// The models Sharplight recognizes whole recordings with on `computer`
/// (`danywhere_core::recognition::models_to_prepare`): the name of each
/// one's file, and the name of its marker among the helper's preparations.
fn recognition_files(computer: Computer) -> Vec<(String, String)> {
    danywhere_core::recognition::models_to_prepare(computer)
        .into_iter()
        .filter_map(|model| {
            let file = model.model_id.rsplit('/').next()?;
            Some((file.to_string(), model.key))
        })
        .collect()
}

/// What Sharplight's recognition of whole recordings needs of this computer
/// and this app (`danywhere_core::recognition::RecognitionHost`).
struct AppRecognitionHost {
    speech: SpeechHelper,
    /// [`recognition_files`] of this computer.
    models: Vec<(String, String)>,
}

impl RecognitionHost for AppRecognitionHost {
    fn computer(&self) -> Computer {
        Computer::this()
    }

    fn runs_here(&self) -> bool {
        self.speech.runs_here
    }

    fn has_helper(&self) -> bool {
        self.speech.helper.is_some()
    }

    fn prepared(&self, model: &Path) -> bool {
        let Some(place) = &self.speech.place else {
            return false;
        };
        let name = model.file_name().and_then(|name| name.to_str());
        let Some((_, key)) = self
            .models
            .iter()
            .find(|(file, _)| Some(file.as_str()) == name)
        else {
            return false;
        };
        match place.due(key, model) {
            Some(false) => true,
            Some(true) => {
                // Whoever asks while it is due sets the preparation going;
                // the worker runs it only while the setting is on. Until it
                // is noted, the transcription worker holds the model.
                self.speech.nudge();
                false
            }
            // What can't be told stays with the worker.
            None => false,
        }
    }
}

/// Sharplight's recognition of whole recordings
/// (`danywhere_core::recognition`): a second process of the helper
/// `danywhere-live-host`, which holds a dictation's model where the core's
/// rule says so. Always there, so that it can say why it doesn't take a
/// model; nothing starts before the first model it takes.
pub fn sharplight_recognition(speech: &SpeechHelper) -> Arc<SharplightRecognition> {
    let engine: Arc<dyn danywhere_core::recognition::RunEngine> = Arc::new(HostEngine::new(
        speech.helper.clone().unwrap_or_default(),
        speech.home.clone(),
    ));
    Arc::new(SharplightRecognition::new(
        engine,
        Arc::new(AppRecognitionHost {
            speech: speech.clone(),
            models: recognition_files(Computer::this()),
        }),
    ))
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

/// The background preparation of the helper
/// (`danywhere_transcription::speech_prepare`) for the preview's model and
/// for the models Sharplight recognizes whole recordings with, to be started
/// once the app can say whether a recording runs.
pub struct LivePreviewPreparation {
    place: Option<Place>,
    models: Arc<ModelManager>,
    background: Arc<OnceLock<Background>>,
}

/// What the preparation of the models Sharplight recognizes whole recordings
/// with asks and tells the app.
pub struct RecognitionPreparation {
    /// Whether the setting `recognition_through_sharplight` is on.
    pub wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// A model's preparation is noted: Sharplight takes it from its next
    /// load on.
    pub prepared: Arc<dyn Fn() + Send + Sync>,
}

impl LivePreviewPreparation {
    /// Starts it. Nothing is prepared while `busy` says a recording runs,
    /// nor while `wanted` says no setting has the preview on (for the
    /// preview's model) or `recognition.wanted` says its setting is off (for
    /// the models of the core's rule on this computer). A build without the
    /// helper has nothing to prepare.
    pub fn start(
        self,
        busy: impl Fn() -> bool + Send + Sync + 'static,
        wanted: impl Fn() -> bool + Send + Sync + 'static,
        recognition: RecognitionPreparation,
    ) {
        let Some(place) = self.place else {
            return;
        };
        // One entry per model the helper is used for: the preview's, which
        // streams, …
        let models = Arc::clone(&self.models);
        let mut items = vec![Item {
            key: PREVIEW_PREPARED.to_string(),
            model: Box::new(move || preview_model(&models)),
            wanted: Box::new(wanted),
            live: true,
            on_prepared: Box::new(|| {}),
        }];
        // … and each model Sharplight recognizes whole recordings with
        // here, without its live path.
        for model in danywhere_core::recognition::models_to_prepare(Computer::this()) {
            let models = Arc::clone(&self.models);
            let wanted = Arc::clone(&recognition.wanted);
            let prepared = Arc::clone(&recognition.prepared);
            items.push(Item {
                key: model.key,
                model: Box::new(move || {
                    models
                        .get_model_path(model.model_id)
                        .ok()
                        .filter(|path| path.is_file())
                }),
                wanted: Box::new(move || wanted()),
                live: false,
                on_prepared: Box::new(move || prepared()),
            });
        }
        let job = HelperJob {
            place,
            busy: Box::new(busy),
            items,
        };
        let background = Background::start(Arc::new(job), Timing::APP);
        // For a setting that is on when the app starts.
        background.nudge();
        let _ = self.background.set(background);
    }
}

/// The preview that shows a dictation's words beside its model
/// (`danywhere_core::live_preview`): the catalog's streaming model in the
/// helper `danywhere-live-host` (`speech`). Always there, so that it can say
/// why it can't run (no helper in this build, the model not downloaded, …);
/// nothing starts before a dictation with the setting on. With it comes the
/// helper's background preparation, which the app starts later.
///
/// A DanyWhere server that offers the preview's model shows the words
/// instead (`server`, `danywhere_core::speech_server`), and this computer's
/// helper wherever it doesn't; without a server set nothing changes.
pub fn live_preview(
    speech: &SpeechHelper,
    models: &Arc<ModelManager>,
    server: &ServerClient,
) -> (Arc<dyn PreviewEngine>, LivePreviewPreparation) {
    let engine = Arc::new(HostEngine::new(
        speech.helper.clone().unwrap_or_default(),
        speech.home.clone(),
    ));
    let preview: Arc<dyn PreviewEngine> = Arc::new(ModelPreview::new(
        engine,
        Arc::new(AppPreviewHost {
            runs_here: speech.runs_here,
            helper: speech.helper.clone(),
            models: Arc::clone(models),
            place: speech.place.clone(),
            background: Arc::clone(&speech.background),
        }),
    ));
    let preview: Arc<dyn PreviewEngine> = match danywhere_core::speech_server::preview_model() {
        Some(model) => Arc::new(PreviewThroughServer::new(
            Arc::new(server.streams(model)),
            Arc::new(server.clone()),
            preview,
        )),
        // The catalog always has the preview's model.
        None => preview,
    };
    let preparation = LivePreviewPreparation {
        place: speech.place.clone(),
        models: Arc::clone(models),
        background: Arc::clone(&speech.background),
    };
    (preview, preparation)
}

/// The app's link to a DanyWhere server
/// (`danywhere_transcription::server_client`), on this computer's network.
/// It dials nothing until the settings name a server.
pub fn server_client() -> ServerClient {
    ServerClient::start(Arc::new(TcpDial))
}

/// A DanyWhere server's recognition of whole recordings
/// (`danywhere_core::speech_server`): the server behind `server` holds a
/// dictation's model where it offers it, and this computer loads nothing
/// meanwhile. Always there; without a server set it takes no model.
pub fn server_recognition(server: &ServerClient) -> Arc<ServerRecognition> {
    Arc::new(ServerRecognition::new(
        Arc::new(server.runs()),
        Arc::new(server.clone()),
    ))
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

    // Sharplight's recognition of whole recordings
    // (`danywhere_core::recognition`).

    /// A helper and its Sharplight folder in `folder`, on a computer that
    /// runs it, as [`speech_helper`] finds them; nothing prepares in the
    /// background.
    fn speech_in(folder: &Path) -> SpeechHelper {
        let helper = folder.join("danywhere-live-host");
        std::fs::write(&helper, b"a helper").unwrap();
        let home = folder.join("sharplight-speech");
        SpeechHelper {
            runs_here: true,
            helper: Some(helper.clone()),
            home: Some(home.clone()),
            place: Some(Place {
                helper,
                home,
                system: "26A123".to_string(),
            }),
            background: Arc::new(OnceLock::new()),
        }
    }

    #[test]
    fn the_rules_models_are_known_by_their_files_on_their_computer() {
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        assert_eq!(
            recognition_files(apple),
            vec![(
                "parakeet-ultra-Q8_0.gguf".to_string(),
                "recognition-parakeet-ultra".to_string()
            )]
        );
        let windows = Computer {
            os: "windows",
            arch: "x86_64",
        };
        assert_eq!(recognition_files(windows), Vec::new());
    }

    #[test]
    fn sharplight_takes_a_model_only_once_the_helper_is_prepared_for_it() {
        use danywhere_transcription::speech_prepare::{marker_path, write_marker, Prepared};
        let folder = tempfile::tempdir().unwrap();
        let speech = speech_in(folder.path());
        let place = speech.place.clone().unwrap();
        let model = folder.path().join("parakeet-ultra-Q8_0.gguf");
        std::fs::write(&model, b"a model").unwrap();
        let host = AppRecognitionHost {
            speech,
            models: vec![(
                "parakeet-ultra-Q8_0.gguf".to_string(),
                "recognition-parakeet-ultra".to_string(),
            )],
        };
        assert!(host.runs_here());
        assert!(host.has_helper());
        assert_eq!(host.computer(), Computer::this());

        assert!(!host.prepared(&model), "nothing is noted yet");
        let noted = Prepared::now(&place.helper, &model, &place.system).unwrap();
        write_marker(
            &marker_path(&place.home, "recognition-parakeet-ultra"),
            &noted,
        )
        .unwrap();
        assert!(host.prepared(&model), "the preparation is noted");

        // A model without a marker of its own, and a file that isn't there:
        // what can't be told stays with the worker.
        let other = folder.path().join("canary-1b-v2-Q8_0.gguf");
        std::fs::write(&other, b"another model").unwrap();
        assert!(!host.prepared(&other));
        assert!(!host.prepared(Path::new("/nowhere/parakeet-ultra-Q8_0.gguf")));

        // A newer file of the model is due again.
        std::fs::write(&model, b"a newer file of the model").unwrap();
        assert!(!host.prepared(&model));
    }

    #[test]
    fn a_build_without_the_helper_says_so_and_takes_no_model() {
        let folder = tempfile::tempdir().unwrap();
        let mut speech = speech_in(folder.path());
        speech.helper = None;
        speech.place = None;
        let host = AppRecognitionHost {
            speech: speech.clone(),
            models: recognition_files(Computer {
                os: "macos",
                arch: "aarch64",
            }),
        };
        assert!(!host.has_helper());
        assert!(!host.prepared(Path::new("/nowhere/parakeet-ultra-Q8_0.gguf")));

        // The recognition is there all the same and says why it can't.
        let recognition = sharplight_recognition(&speech);
        assert_eq!(
            recognition.ready(
                Some("parakeet-ultra"),
                Path::new("/nowhere/parakeet-ultra-Q8_0.gguf"),
                true
            ),
            Err(danywhere_core::recognition::Unavailable::NoHelper)
        );
        // Nothing to nudge in a build that prepares nothing.
        speech.nudge();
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
