//! DanyWhere: the app's side of the managers' ports (layer rework, step
//! 1e-a). The managers hold no `AppHandle`: they get the settings file, the
//! notices, the overlay and the tray, and the post-processing as ports.
//! This module gives them the app's, as types of its own around the handle
//! (a port of the core can't be implemented for `AppHandle` once the core
//! is a crate of its own), and builds their hosts.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use tauri::{AppHandle, Manager};

use crate::app_ports::AppSide;
use crate::settings_store::AppSettingsFile;
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_paths::AppPaths;
use danywhere_core::dictation_context::ContextQuery;
use danywhere_core::events::EventSink;
use danywhere_core::live_preview::{
    ModelPreview, PreviewEngine, PreviewHost, LIVE_HOST, LIVE_HOST_ENV, LIVE_HOST_HOME,
    PREVIEW_MODEL_ID,
};
use danywhere_core::model_note::{note_of, ModelFacts, ModelNote, NotedModel};
use danywhere_core::named_helper::NamedHelper;
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::recognition::{
    models_to_prepare, FileFamily, Preparation, PreparedModel, RecognitionHost,
    SharplightRecognition,
};
use danywhere_core::server_choice::{ChosenServer, ChosenStreams};
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::speech_server::{PreviewThroughServer, ServerRecognition};
use danywhere_core::surface::Surface;
use danywhere_core::test_audio::TestAudio;
use danywhere_storage::history::HistoryManager;
use danywhere_transcription::language_detection::identifier::{
    HelperIdentifier, LanguageIdentifier,
};
use danywhere_transcription::model::{fetch_after, ModelManager, IDENTIFIER_TRIES};
use danywhere_transcription::server_client::{ServerClient, Target, TcpDial};
use danywhere_transcription::sharplight_client::{SharplightClient, SharplightTarget};
use danywhere_transcription::speech_devices::{has_gpu, HelperDevices};
use danywhere_transcription::speech_host::HostEngine;
use danywhere_transcription::speech_prepare::own_files::{file_key, model_of, OwnFiles};
use danywhere_transcription::speech_prepare::{
    Background, HelperJob, Item, Kind, Place, Standing, Timing, Tries,
};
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

    fn was_unreadable(&self) -> bool {
        AppSettingsFile(&self.0).was_unreadable()
    }

    fn kept_workflows(&self) -> Option<serde_json::Value> {
        AppSettingsFile(&self.0).kept_workflows()
    }

    fn keep_workflows(&self, value: serde_json::Value) {
        AppSettingsFile(&self.0).keep_workflows(value);
    }

    fn local_models(&self) -> danywhere_core::post_process_setup::LocalModels {
        AppSettingsFile(&self.0).local_models()
    }

    fn effort_memory(&self) -> danywhere_core::post_process_effort::EffortMemory {
        AppSettingsFile(&self.0).effort_memory()
    }

    fn generation(&self) -> Option<danywhere_core::settings::Generation> {
        AppSettingsFile(&self.0).generation()
    }

    fn settled_at(&self) -> Option<danywhere_core::settings::Generation> {
        AppSettingsFile(&self.0).settled_at()
    }

    fn note_settled(&self, generation: danywhere_core::settings::Generation) {
        AppSettingsFile(&self.0).note_settled(generation);
    }

    fn changed(&self) {
        AppSettingsFile(&self.0).changed();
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
        let history = self.0.try_state::<Arc<HistoryManager>>();
        danywhere_core::runtime::block_on(crate::actions::process_transcription_output_with(
            &self.0,
            history
                .as_deref()
                .map(|history| history.as_ref() as &dyn crate::actions::HistoryAsked),
            settings,
            transcription,
            post_process,
            context,
            prompt_ids,
            spoken_instruction,
            None,
        ))
    }
}

/// The transcription's host in the app. The microphone is asked through the
/// app's state when the idle watcher looks: it is set up after the
/// transcription manager, and not at all in a headless run. `speech` is the
/// helper Sharplight recognizes whole recordings in, in a headless run too,
/// and identifies the spoken language for Auto with the identifier among
/// `models`.
pub fn transcription_host(
    app: &AppHandle,
    speech: &SpeechHelper,
    models: &Arc<ModelManager>,
) -> TranscriptionHost {
    let recording_app = app.clone();
    TranscriptionHost {
        settings: settings_file(app),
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
        language: language_identifier(speech, models),
    }
}

/// The speech helper's identifier of the spoken language for Auto
/// (`danywhere_transcription::language_detection::identifier`), in a process
/// of the helper of its own: on a computer that runs the helper, in a build
/// that has it. Tells `models` so, which then keeps its files on disk.
/// `None` elsewhere.
pub fn language_identifier(
    speech: &SpeechHelper,
    models: &Arc<ModelManager>,
) -> Option<Arc<dyn LanguageIdentifier>> {
    let helper = speech.helper.clone().filter(|_| speech.runs_here)?;
    models.identify_through_helper(true);
    let found = Arc::clone(models);
    let identifier: Arc<dyn LanguageIdentifier> = Arc::new(HelperIdentifier::new(
        HostEngine::new(helper, speech.home.clone()),
        Arc::new(move || found.language_identifier_folder()),
    ));
    Some(identifier)
}

/// Fetches the speech helper's language detector in the background where it
/// is due (`ModelManager::language_identifier_due`): an installation from
/// before it would have none until its next model download. A while after
/// the start, and again after a failure (`IDENTIFIER_TRIES`). First deletes
/// the detector older versions downloaded, which nothing reads any more.
pub fn fetch_due_language_identifier(models: &Arc<ModelManager>) {
    let models = Arc::clone(models);
    let spawned = std::thread::Builder::new()
        .name("language-identifier".to_string())
        .spawn(move || {
            models.remove_old_language_detector();
            fetch_after(&IDENTIFIER_TRIES, std::thread::sleep, || {
                tauri::async_runtime::block_on(models.fetch_due_language_identifier())
            })
        });
    if let Err(error) = spawned {
        log::error!("Cannot look for the speech helper's language detector: {error}");
    }
}

/// Where the live preview's helper may be on `os`, in the order DanyWhere
/// looks: the program [`LIVE_HOST_ENV`] names where this build takes one
/// (`named`), then inside the app (the folder `danywhere-live-host` among the
/// app's resources, `bundled`, as `AppPaths::resource` resolves it: macOS
/// `Contents/Resources/`, Windows the program's folder, Linux
/// `/usr/lib/DanyWhere/`), beside the local model's helper
/// (`local_llm::engine::sharplight_locations`). A folder of its own: the two
/// helpers carry different Sharplight versions, each with its own shader
/// compiler library of the same name.
pub fn live_host_locations(os: &str, named: &NamedHelper, bundled: Option<&Path>) -> Vec<PathBuf> {
    let file = if os == "windows" {
        format!("{LIVE_HOST}.exe")
    } else {
        LIVE_HOST.to_string()
    };
    let mut places: Vec<PathBuf> = named.program().map(Path::to_path_buf).into_iter().collect();
    if let Some(bundled) = bundled {
        places.push(bundled.join(file));
    }
    places
}

/// The helper `danywhere-live-host`, which holds the speech models on this
/// computer, for both of its uses: the preview beside a dictation's model
/// ([`live_preview`]) and the recognition of whole recordings
/// ([`sharplight_recognition`]). Each use has a process of its own; they
/// share the program, its Sharplight folder and its preparation in the
/// background.
#[derive(Clone)]
pub struct SpeechHelper {
    /// This computer runs a Sharplight helper at all
    /// (`local_llm::engine::runs_here`: no Intel Mac, an x86_64 processor
    /// with the instructions the helpers are built for).
    runs_here: bool,
    /// The program found at startup, if this build has one.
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
    /// The model files in use that are no offered model's, which the helper
    /// is prepared for as well
    /// (`danywhere_core::recognition::switch_of_file`).
    own: Arc<OwnFiles>,
    /// The model file a load asked for last while its preparation was due: the
    /// CPU runs it until then, so it is prepared before all others.
    waiting: Arc<Mutex<Option<PathBuf>>>,
    /// What became of the background's preparations.
    tries: Arc<Tries>,
    /// The compute devices the helper `danywhere-live-host` sees, read once
    /// when first asked (`danywhere_transcription::speech_devices`): none
    /// where no helper runs.
    devices: Arc<HelperDevices>,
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

    /// Whether this computer runs the helper and this build has one.
    pub fn has_helper(&self) -> bool {
        self.runs_here && self.helper.is_some()
    }

    /// The compute devices the speech helper sees: what tells whether this
    /// computer has a GPU for speech.
    pub fn devices(&self) -> &Arc<HelperDevices> {
        &self.devices
    }

    /// What the header of the model file `model` says of its family; `None`
    /// where it can't be read.
    pub fn family_of(&self, model: &Path) -> Option<FileFamily> {
        self.own.family(model)
    }

    /// Whether this computer has no GPU for speech, so that there is nothing
    /// to prepare: the helper runs every model on the CPU, where nothing is
    /// compiled. Not while the devices haven't been read, which the app does
    /// at its start. Never waits.
    fn has_no_gpu(&self) -> bool {
        self.devices
            .known()
            .is_some_and(|devices| !devices.is_empty() && !has_gpu(&devices))
    }

    /// What there is to say of the model in the file `model`
    /// (`danywhere_core::model_note`). `on_cpu`: the settings have the helper
    /// run on the CPU (`speech_devices::helper_on_cpu`).
    pub fn note_of(&self, model: &Path, on_cpu: bool) -> Option<ModelNote> {
        let standing = self.standing(&recognition_files(), model);
        // What the worker still prepares: not what it gave up, and a file that
        // is no offered model's only once something asked for it.
        let will_be_prepared = |key: &str, offered: bool| {
            self.background
                .get()
                .is_some_and(|background| !background.gave_up())
                && !self.tries.gave_up(key, model)
                && (offered || self.own.asked().iter().any(|asked| asked == model))
        };
        note_of(ModelFacts {
            refused: matches!(standing, Some((Standing::Refused(_), ..))),
            preparing: matches!(&standing, Some((Standing::Due, key, offered))
                if will_be_prepared(key, *offered)),
            slow_on_the_cpu: self
                .own
                .family(model)
                .is_some_and(|family| family.slow_without_gpu(std::env::consts::ARCH)),
            cpu_only: on_cpu || self.has_no_gpu(),
        })
    }

    /// How the model file `model` stands with the helper, the name of its
    /// marker, and whether it is one of the `offered` models
    /// ([`recognition_files`]); `None` where nothing can be told.
    fn standing(
        &self,
        offered: &[(String, String)],
        model: &Path,
    ) -> Option<(Standing, String, bool)> {
        let place = self.place.as_ref()?;
        let (key, offered) = match offered_marker(offered, model) {
            Some(key) => (key.to_string(), true),
            None => (file_key(model), false),
        };
        Some((place.standing(&key, model)?, key, offered))
    }

    /// The model file a load asked for last while its preparation was due.
    fn waiting(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The files to prepare before all others, the most urgent first: the one a
/// dictation runs on the CPU until then (`waiting`), then those of the models
/// the settings chose (`chosen`, the profile in use first), where `file` finds
/// them on disk.
fn urgent_files(
    waiting: Option<PathBuf>,
    chosen: Vec<String>,
    file: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let chosen = chosen.iter().filter_map(|model| file(model));
    waiting.into_iter().chain(chosen).collect()
}

/// What [`speech_helper`] found on this computer.
struct Found {
    /// The helper `danywhere-live-host`, if this build has one.
    helper: Option<PathBuf>,
    /// The app's data folder.
    data: Option<PathBuf>,
    /// This computer runs a Sharplight helper at all.
    runs_here: bool,
    /// The system's build, which a preparation is noted for.
    system: String,
}

/// Says in the log which compute devices the speech helper sees, or why it
/// sees none. Reading them opens the GPU's driver, so the app calls this off
/// its start's path.
pub fn report_speech_devices(speech: &SpeechHelper) {
    match speech.devices().get() {
        Ok(devices) => log::info!(
            "Speech helper: {} compute device(s): [{}]",
            devices.len(),
            devices
                .iter()
                .map(|d| format!("{}:{} {} ({:?})", d.provider, d.index, d.name, d.kind))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Err(error) => log::info!("Speech helper: no compute devices listed ({error})"),
    }
}

/// The speech helper of what was found: the program, its Sharplight folder,
/// and where it prepares on a computer that runs it.
fn speech_helper_from(found: Found) -> SpeechHelper {
    let home = found.data.map(|data| data.join(LIVE_HOST_HOME));
    let here = found.helper.clone().filter(|_| found.runs_here);
    let place = here.clone().zip(home.clone()).map(|(helper, home)| Place {
        helper,
        home,
        system: found.system,
    });
    SpeechHelper {
        runs_here: found.runs_here,
        helper: found.helper,
        home: home.clone(),
        place,
        background: Arc::new(OnceLock::new()),
        own: Arc::default(),
        waiting: Arc::default(),
        tries: Arc::default(),
        devices: Arc::new(HelperDevices::new(here, home)),
    }
}

/// The helper program the environment variable `variable` names, where this
/// build takes one ([`NamedHelper`]).
pub fn named_helper(app: &AppHandle, variable: &str) -> NamedHelper {
    NamedHelper::read(&app.config().identifier, cfg!(debug_assertions), variable)
}

/// Looks for the helper ([`live_host_locations`]) and says in the log which
/// it is.
pub fn speech_helper(app: &AppHandle, paths: &AppPaths) -> SpeechHelper {
    let bundled = paths.resource(LIVE_HOST).ok();
    let places = live_host_locations(
        std::env::consts::OS,
        &named_helper(app, LIVE_HOST_ENV),
        bundled.as_deref(),
    );
    let speech = speech_helper_from(Found {
        helper: places.iter().find(|place| place.is_file()).cloned(),
        data: paths.data_dir().ok(),
        runs_here: crate::local_llm::engine::runs_here(),
        system: crate::local_llm::prepare::os_build(),
    });
    match &speech.helper {
        Some(program) => log::info!("Live preview: its helper is {}", program.display()),
        None => log::info!(
            "Live preview: this build has no helper (looked at {places:?}); only a streaming \
             model shows words"
        ),
    }
    speech
}

/// Whether the helper's preparation of `model` for whole recordings takes
/// its live path along: for a model whose own stream writes the text and
/// streams in the helper (`danywhere_core::recognition::streams_in_helper`),
/// whose first stream should compile nothing either.
fn prepares_live_path(model: &PreparedModel) -> bool {
    danywhere_core::recognition::streams_in_helper(danywhere_core::catalog::catalog_id(
        model.model_id,
    ))
}

/// The update interval `model`'s live path is prepared at, where its own
/// stream in the helper has one other than the helper's
/// (`danywhere_core::recognition::own_stream_update_ms`), so that its
/// streams compile nothing either.
fn prepared_update_ms(model: &PreparedModel) -> Option<u32> {
    if !prepares_live_path(model) {
        return None;
    }
    danywhere_core::recognition::own_stream_update_ms(danywhere_core::catalog::catalog_id(
        model.model_id,
    ))
}

/// The models DanyWhere offers (`danywhere_core::recognition::models_to_prepare`):
/// the name of each one's file, and the name of its marker among the
/// helper's preparations.
fn recognition_files() -> Vec<(String, String)> {
    models_to_prepare()
        .into_iter()
        .filter_map(|model| {
            let file = model.model_id.rsplit('/').next()?;
            Some((file.to_string(), model.key))
        })
        .collect()
}

/// The name of the marker of the model file `model` among `models`
/// ([`recognition_files`]), by the file's name; `None` for a file that is no
/// offered model's, whose marker its path names ([`file_key`]).
fn offered_marker<'a>(models: &'a [(String, String)], model: &Path) -> Option<&'a str> {
    let name = model.file_name().and_then(|name| name.to_str());
    models
        .iter()
        .find(|(file, _)| Some(file.as_str()) == name)
        .map(|(_, key)| key.as_str())
}

/// The preparations of the model files in use that are no offered model's
/// (`own`), each of a family the helper runs. A file whose own stream runs
/// in the helper, another quantization of such a model, is prepared as that
/// model is.
fn own_preparations(own: &OwnFiles, recognition: &RecognitionPreparation) -> Vec<Item> {
    own.asked()
        .into_iter()
        .filter(|file| own.family(file).is_some_and(|family| family.stays()))
        .map(|file| {
            let model = model_of(&file);
            let live = danywhere_core::recognition::streams_in_helper(model);
            let wanted = Arc::clone(&recognition.wanted);
            let changed = Arc::clone(&recognition.changed);
            Item {
                key: file_key(&file),
                kind: Kind::OwnFile,
                model: Box::new(move || file.is_file().then(|| file.clone())),
                wanted: Box::new(move || wanted()),
                live,
                update_ms: danywhere_core::recognition::own_stream_update_ms(model)
                    .filter(|_| live),
                on_change: Box::new(move || changed()),
            }
        })
        .collect()
}

/// The speech models on this computer with something to say of them
/// ([`SpeechHelper::note_of`]).
pub fn model_notes(speech: &SpeechHelper, models: &ModelManager, on_cpu: bool) -> Vec<NotedModel> {
    models
        .get_available_models()
        .into_iter()
        .filter(|model| model.is_downloaded)
        .filter_map(|model| {
            let file = models.get_model_path(&model.id).ok()?;
            let note = speech.note_of(&file, on_cpu)?;
            Some(NotedModel {
                model_id: model.id,
                note,
            })
        })
        .collect()
}

/// What Sharplight's recognition of whole recordings needs of this computer
/// and this app (`danywhere_core::recognition::RecognitionHost`).
struct AppRecognitionHost {
    speech: SpeechHelper,
    /// [`recognition_files`].
    models: Vec<(String, String)>,
}

impl RecognitionHost for AppRecognitionHost {
    fn runs_here(&self) -> bool {
        self.speech.runs_here
    }

    fn has_helper(&self) -> bool {
        self.speech.helper.is_some()
    }

    fn preparation(&self, model: &Path) -> Preparation {
        if self.speech.has_no_gpu() {
            return Preparation::NoGpu;
        }
        match self.speech.standing(&self.models, model) {
            Some((Standing::Prepared, ..)) => Preparation::Done,
            Some((Standing::Due, _, offered)) => {
                // Whoever asks while it is due sets the preparation going.
                if !offered {
                    self.speech.own.ask(model);
                }
                let Some(background) = self.speech.background.get() else {
                    return Preparation::AtLoad;
                };
                *self.speech.waiting() = Some(model.to_path_buf());
                background.nudge();
                // Also where it was given up or is put off: the CPU runs the
                // model, instead of a dictation that waits for a GPU the
                // helper fails on or has no room on.
                Preparation::Pending
            }
            Some((Standing::Refused(_), ..)) | None => Preparation::AtLoad,
        }
    }

    fn family(&self, model: &Path) -> Option<FileFamily> {
        self.speech.own.family(model)
    }

    fn refuses(&self, model: &Path) -> bool {
        matches!(
            self.speech.standing(&self.models, model),
            Some((Standing::Refused(_), ..))
        )
    }

    fn refused(&self, model: &Path, reason: &str) {
        if let Some(place) = &self.speech.place {
            let key = offered_marker(&self.models, model)
                .map(str::to_string)
                .unwrap_or_else(|| file_key(model));
            place.refuse(&key, model, reason);
        }
    }
}

/// Sharplight's recognition of whole recordings
/// (`danywhere_core::recognition`): a second process of the helper
/// `danywhere-live-host`, which holds a dictation's model. Always there, so
/// that it can say why it can't take a model; nothing starts before the
/// first model it takes.
pub fn sharplight_recognition(speech: &SpeechHelper) -> Arc<SharplightRecognition> {
    let engine: Arc<dyn danywhere_core::recognition::RunEngine> = Arc::new(HostEngine::new(
        speech.helper.clone().unwrap_or_default(),
        speech.home.clone(),
    ));
    Arc::new(SharplightRecognition::new(
        engine,
        Arc::new(AppRecognitionHost {
            speech: speech.clone(),
            models: recognition_files(),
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
    speech: SpeechHelper,
    models: Arc<ModelManager>,
    /// Whether the settings have the helper run on the CPU
    /// (`speech_devices::helper_on_cpu`), where nothing is compiled.
    on_cpu: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl PreviewHost for AppPreviewHost {
    fn runs_here(&self) -> bool {
        self.speech.runs_here
    }

    fn has_helper(&self) -> bool {
        self.speech.helper.is_some()
    }

    fn model(&self) -> Option<PathBuf> {
        preview_model(&self.models)
    }

    fn prepared(&self, model: &Path) -> bool {
        preview_prepared(&self.speech, (self.on_cpu)(), model)
    }
}

/// Whether the helper of `speech` is prepared for the preview's model file
/// `model`, so that the preview's words need not wait; `on_cpu`: the settings
/// have the helper run on the CPU, where there is nothing to prepare.
fn preview_prepared(speech: &SpeechHelper, on_cpu: bool, model: &Path) -> bool {
    if on_cpu || speech.has_no_gpu() {
        return true;
    }
    // What can't be told is not held back: the helper then prepares at its
    // first load, and that dictation's words show late.
    let due = speech
        .place
        .as_ref()
        .and_then(|place| place.due(PREVIEW_PREPARED, model))
        .unwrap_or(false);
    if due {
        if let Some(background) = speech.background.get() {
            // Whoever asks while it is due sets the preparation going; the
            // worker runs it only while a setting has the preview on.
            background.nudge();
            // A preparation that keeps failing, or finds no room on the GPU,
            // holds nothing back: the helper then gets its chance at a
            // dictation, on the CPU where it has to.
            if background.gave_up() || speech.tries.is_put_off(PREVIEW_PREPARED) {
                return true;
            }
        }
    }
    !due
}

/// The background preparation of the helper
/// (`danywhere_transcription::speech_prepare`) for the preview's model and
/// for the models Sharplight recognizes whole recordings with, to be started
/// once the app can say whether a recording runs.
pub struct LivePreviewPreparation {
    speech: SpeechHelper,
    models: Arc<ModelManager>,
}

/// What the preparation of the models Sharplight recognizes whole recordings
/// with asks and tells the app.
pub struct RecognitionPreparation {
    /// Whether anything is to be prepared, the preview's model included:
    /// where the settings have the helper run on the CPU alone, it compiles
    /// nothing (`speech_devices::helper_on_cpu`). On a computer without a GPU
    /// nothing is prepared whatever this says.
    pub wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    /// How a model stands with the helper changed: it is prepared now, or
    /// the helper refused its file.
    pub changed: Arc<dyn Fn() + Send + Sync>,
    /// The models the settings choose now, the profile in use first
    /// (`danywhere_core::recognition::chosen_models`): they are prepared
    /// before the others. A file among them that is no offered model's when the
    /// app starts is prepared as well; one chosen later is asked for by its
    /// first load.
    pub chosen: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
}

impl LivePreviewPreparation {
    /// Starts it. Nothing is prepared while `busy` says a dictation is under way,
    /// nor while `wanted` says no setting has the preview on (for the
    /// preview's model) or `recognition.wanted` says the helper runs on the
    /// CPU alone (for a dictation's models). A build without the helper has
    /// nothing to prepare.
    pub fn start(
        self,
        busy: impl Fn() -> bool + Send + Sync + 'static,
        wanted: impl Fn() -> bool + Send + Sync + 'static,
        recognition: RecognitionPreparation,
    ) {
        let Self { speech, models } = self;
        let Some(place) = speech.place.clone() else {
            return;
        };
        // Nothing is compiled on the CPU.
        let on_a_gpu: Arc<dyn Fn() -> bool + Send + Sync> = {
            let (speech, wanted) = (speech.clone(), Arc::clone(&recognition.wanted));
            Arc::new(move || wanted() && !speech.has_no_gpu())
        };
        let recognition = RecognitionPreparation {
            wanted: Arc::clone(&on_a_gpu),
            ..recognition
        };
        // One entry per model the helper is used for: the preview's, which
        // streams, …
        let preview = Arc::clone(&models);
        let mut items = vec![Item {
            key: PREVIEW_PREPARED.to_string(),
            kind: Kind::Preview,
            model: Box::new(move || preview_model(&preview)),
            wanted: Box::new(move || wanted() && on_a_gpu()),
            live: true,
            // The preview's process streams at the helper's own interval.
            update_ms: None,
            on_change: Box::new(|| {}),
        }];
        // … and each model DanyWhere offers, without its live path unless
        // its own stream runs there.
        for model in models_to_prepare() {
            let models = Arc::clone(&models);
            let wanted = Arc::clone(&recognition.wanted);
            let changed = Arc::clone(&recognition.changed);
            let live = prepares_live_path(&model);
            let update_ms = prepared_update_ms(&model);
            items.push(Item {
                key: model.key,
                kind: Kind::CatalogFile,
                model: Box::new(move || {
                    models
                        .get_model_path(model.model_id)
                        .ok()
                        .filter(|path| path.is_file())
                }),
                wanted: Box::new(move || wanted()),
                live,
                update_ms,
                on_change: Box::new(move || changed()),
            });
        }
        // … and the files in use that are no offered model's: those the
        // settings chose, and what a load asks for later.
        let offered = recognition_files();
        for model in (recognition.chosen)() {
            if let Ok(file) = models.get_model_path(&model) {
                if offered_marker(&offered, &file).is_none() {
                    speech.own.ask(&file);
                }
            }
        }
        let (own, asks, chosen) = (
            Arc::clone(&speech.own),
            speech.clone(),
            Arc::clone(&recognition.chosen),
        );
        let job = HelperJob {
            place,
            busy: Box::new(busy),
            items,
            own: Box::new(move || own_preparations(&own, &recognition)),
            urgent: Box::new(move || {
                urgent_files(asks.waiting().clone(), chosen(), |model| {
                    models.get_model_path(model).ok()
                })
            }),
            tries: Arc::clone(&speech.tries),
        };
        let background = Background::start(Arc::new(job), Timing::APP);
        // For a setting that is on when the app starts.
        background.nudge();
        let _ = speech.background.set(background);
    }
}

/// The preview that shows a dictation's words beside its model
/// (`danywhere_core::live_preview`): the catalog's streaming model in the
/// helper `danywhere-live-host` (`speech`). Always there, so that it can say
/// why it can't run (no helper in this build, the model not downloaded, …);
/// nothing starts before a dictation with the setting on. With it comes the
/// helper's background preparation, which the app starts later.
///
/// A server that offers the preview's model shows the words instead, of the
/// kind the settings choose (`danywhere_core::server_choice`): the
/// DanyWhere server behind `server` (`danywhere_core::speech_server`) or the
/// Sharplight server behind `sharplight`; this computer's helper shows them
/// wherever the chosen server doesn't offer the model. Without a server set
/// nothing changes.
pub fn live_preview(
    speech: &SpeechHelper,
    models: &Arc<ModelManager>,
    server: &ServerClient,
    sharplight: &SharplightClient,
    settings: Arc<dyn SettingsFile + Send + Sync>,
) -> (Arc<dyn PreviewEngine>, LivePreviewPreparation) {
    // The preview computes where the application's setting says, as a
    // dictation's whole recordings do (`speech_devices::helper_on_cpu`).
    let on_cpu: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(move || {
        danywhere_transcription::speech_devices::helper_on_cpu(
            danywhere_core::settings::load(&*settings).transcribe_accelerator,
            danywhere_transcription::speech_devices::gpu_disabled_for_host(),
        )
    });
    let streams_on_cpu = Arc::clone(&on_cpu);
    let engine = Arc::new(
        HostEngine::new(
            speech.helper.clone().unwrap_or_default(),
            speech.home.clone(),
        )
        .streams_on_cpu_when(move || streams_on_cpu()),
    );
    let preview: Arc<dyn PreviewEngine> = Arc::new(ModelPreview::new(
        engine,
        Arc::new(AppPreviewHost {
            speech: speech.clone(),
            models: Arc::clone(models),
            on_cpu,
        }),
    ));
    let preview: Arc<dyn PreviewEngine> = match danywhere_core::speech_server::preview_model() {
        Some(model) => {
            let chosen = ChosenStreams::new(vec![
                (
                    Arc::new(server.streams(model))
                        as Arc<dyn danywhere_core::speech_engine::SpeechEngine>,
                    Arc::new(server.clone()) as Arc<dyn danywhere_core::speech_server::ServerLink>,
                ),
                (
                    Arc::new(sharplight.streams(model)),
                    Arc::new(sharplight.clone()),
                ),
            ]);
            Arc::new(PreviewThroughServer::new(chosen.clone(), chosen, preview))
        }
        // The catalog always has the preview's model.
        None => preview,
    };
    let preparation = LivePreviewPreparation {
        speech: speech.clone(),
        models: Arc::clone(models),
    };
    (preview, preparation)
}

/// The app's link to a DanyWhere server
/// (`danywhere_transcription::server_client`), on this computer's network.
/// It dials nothing until the settings name a server.
pub fn server_client() -> ServerClient {
    ServerClient::start(Arc::new(TcpDial))
}

/// The server that link is to hold a session with, as `settings` have it
/// now: the one the core says is in use
/// (`danywhere_core::speech_server::server_in_use`), none while no address
/// is set or the switch "Use Server" is off.
pub fn server_target(settings: &AppSettings) -> Option<Target> {
    danywhere_core::speech_server::server_in_use(settings)
        .and_then(|(address, key)| Target::from_settings(address, key))
}

/// The file in the app's data directory where the link to a Sharplight
/// server keeps what the server offered last (no key, token or person in
/// it: `sharplight_client/known.rs`).
pub const SHARPLIGHT_OFFER_FILE: &str = "sharplight-offer.json";

/// The app's link to a Sharplight server
/// (`danywhere_transcription::sharplight_client`), keeping what the server
/// offered last in `offer_file`. It asks nothing until the settings choose a
/// Sharplight server, and with a known offer only when a dictation starts,
/// somebody looks at the server's page or the settings change.
pub fn sharplight_client(offer_file: Option<std::path::PathBuf>) -> SharplightClient {
    SharplightClient::start_keeping(offer_file)
}

/// The Sharplight server that link is to ask, as `settings` have it now
/// (`danywhere_core::sharplight_server::sharplight_in_use`): none while the
/// settings choose a DanyWhere server, no address is set or the switch "Use
/// Server" is off. It asks with the sign-in from the app made for that
/// server, else with the key the user pasted, else with nothing; both live
/// in the sign-in file (`server_signin`), which `sign_ins` holds, none in a
/// run without it.
pub fn sharplight_target(
    settings: &AppSettings,
    sign_ins: Option<&crate::server_signin::commands::ServerSignIns>,
) -> Option<SharplightTarget> {
    let address = danywhere_core::sharplight_server::sharplight_in_use(settings)?;
    let Some(sign_ins) = sign_ins else {
        return SharplightTarget::from_settings(address, "");
    };
    match sign_ins.source_for(address) {
        Some(source) => SharplightTarget::signed_in(address, source),
        None => {
            SharplightTarget::from_settings(address, &sign_ins.pasted_key().unwrap_or_default())
        }
    }
}

/// A server's recognition of whole recordings
/// (`danywhere_core::speech_server`), with whichever kind of server the
/// settings choose (`danywhere_core::server_choice`): the DanyWhere server
/// behind `server` or the Sharplight server behind `sharplight` holds a
/// dictation's model where it offers it, and this computer loads nothing
/// meanwhile. Always there; without a server set it takes no model.
/// `credential` says what the app asks the server with now
/// (`chosen_server::credential_now`).
pub fn server_recognition(
    server: &ServerClient,
    sharplight: &SharplightClient,
    credential: Arc<dyn Fn() -> danywhere_core::server_dictation::ServerCredential + Send + Sync>,
) -> Arc<ServerRecognition> {
    let chosen = ChosenServer::new(vec![
        (
            Arc::new(server.runs()) as Arc<dyn danywhere_core::recognition::RunEngine>,
            Arc::new(server.clone()) as Arc<dyn danywhere_core::speech_server::ServerLink>,
        ),
        (Arc::new(sharplight.runs()), Arc::new(sharplight.clone())),
    ]);
    Arc::new(chosen.recognition().with_credential(credential))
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
        work: app
            .state::<danywhere_core::updates::install::AppWork>()
            .inner()
            .clone(),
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

/// The file in the app's data folder that notes a microphone level a
/// recording raised, until it is back (`danywhere_audio::recorder::input_level`).
pub const RAISED_LEVEL_FILE: &str = "raised_microphone_level.txt";

/// The recorder's microphone levels: the system's, with the note of a
/// raised one in the app's data folder ([`RAISED_LEVEL_FILE`]), or in the
/// temporary folder where the data folder is unknown.
pub fn input_level(app: &AppHandle) -> danywhere_audio::recorder::input_level::InputLevelHost {
    let note = app
        .state::<AppPaths>()
        .data_file(RAISED_LEVEL_FILE)
        .unwrap_or_else(|_| {
            log::warn!(
                "No data folder for the raised microphone level's note; using the temporary folder"
            );
            std::env::temp_dir().join(format!("danywhere-{RAISED_LEVEL_FILE}"))
        });
    danywhere_audio::recorder::input_level::InputLevelHost::system(note)
}

/// The file in the app's data folder that notes an output a recording
/// muted, until its sound is back (`danywhere_audio::recorder::output_mute`).
pub const MUTED_OUTPUT_FILE: &str = "muted_output.txt";

/// The recorder's output devices: the system's, with the note of a muted
/// one in the app's data folder ([`MUTED_OUTPUT_FILE`]), or in the
/// temporary folder where the data folder is unknown.
pub fn output_mute(app: &AppHandle) -> danywhere_audio::recorder::OutputMute {
    let note = app
        .state::<AppPaths>()
        .data_file(MUTED_OUTPUT_FILE)
        .unwrap_or_else(|_| {
            log::warn!("No data folder for the muted output's note; using the temporary folder");
            std::env::temp_dir().join(format!("danywhere-{MUTED_OUTPUT_FILE}"))
        });
    danywhere_audio::recorder::OutputMute::system(note)
}

/// Gives back what the recorder changed in the system (a muted output, a
/// raised microphone level) when Tauri cleans up before the process ends,
/// also where that never reaches `RunEvent::Exit`: the updater on Windows,
/// which ends the process itself to run the installer
/// (`tauri_plugin_updater`'s `on_before_exit`), and a restart that falls
/// back to ending at once. It lies in the app's resource table, which
/// `AppHandle::cleanup_before_exit` clears; at a normal end `RunEvent::Exit`
/// has given everything back already, and this finds nothing left.
struct PutBackAtCleanup(Arc<danywhere_audio::recorder::AudioRecordingManager>);

impl tauri::Resource for PutBackAtCleanup {}

impl Drop for PutBackAtCleanup {
    fn drop(&mut self) {
        self.0.put_back_at_exit();
    }
}

/// Puts `recorder`'s [`PutBackAtCleanup`] into the app's resource table.
pub fn put_back_at_cleanup(
    app: &AppHandle,
    recorder: Arc<danywhere_audio::recorder::AudioRecordingManager>,
) {
    app.resources_table().add(PutBackAtCleanup(recorder));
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

    fn prepared(host: &AppRecognitionHost, model: &Path) -> bool {
        host.preparation(model) == Preparation::Done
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
            live_host_locations("macos", &NamedHelper::Program(env.clone()), Some(bundled)),
            vec![env, bundled.join("danywhere-live-host")]
        );
    }

    #[test]
    fn on_windows_the_live_host_is_an_exe() {
        let bundled = Path::new("C:/Program Files/DanyWhere/danywhere-live-host");
        assert_eq!(
            live_host_locations("windows", &NamedHelper::NotSet, Some(bundled)),
            vec![bundled.join("danywhere-live-host.exe")]
        );
        assert_eq!(
            live_host_locations(
                "linux",
                &NamedHelper::NotSet,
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
            live_host_locations(
                "macos",
                &NamedHelper::choose("com.pais.handy.dev", true, Some("".into())),
                None
            ),
            Vec::<PathBuf>::new()
        );
        // The variable alone is enough: a helper tried in Dev.
        assert_eq!(
            live_host_locations(
                "macos",
                &NamedHelper::Program(PathBuf::from("/tmp/h")),
                None
            ),
            vec![PathBuf::from("/tmp/h")]
        );
    }

    #[test]
    fn a_release_runs_its_own_speech_helper_whatever_the_variable_names() {
        let bundled = Path::new("/usr/lib/DanyWhere/danywhere-live-host");
        let places = |os: &str, identifier: &str, bundled: Option<&Path>| {
            let named = NamedHelper::choose(identifier, false, Some("/tmp/try/helper".into()));
            live_host_locations(os, &named, bundled)
        };
        let release = release_identifier();
        for os in ["macos", "windows", "linux"] {
            let own = live_host_locations(os, &NamedHelper::NotSet, Some(bundled));
            assert_eq!(places(os, &release, Some(bundled)), own, "{os}");
            // A package without a helper takes none from outside either.
            assert_eq!(places(os, &release, None), Vec::<PathBuf>::new(), "{os}");
            // The test builds, release builds by their profile, try it first.
            for test_build in danywhere_core::test_audio::TEST_BUILD_IDENTIFIERS {
                let tried = places(os, test_build, Some(bundled));
                assert_eq!(tried[0], PathBuf::from("/tmp/try/helper"), "{test_build}");
                assert_eq!(tried[1..], own, "{test_build}");
            }
        }
    }

    /// What [`speech_helper`] found in `folder`: a helper, on a computer that
    /// runs it.
    fn found_in(folder: &Path) -> Found {
        Found {
            helper: Some(folder.join("danywhere-live-host")),
            data: Some(folder.to_path_buf()),
            runs_here: true,
            system: "26A123".to_string(),
        }
    }

    #[test]
    fn the_helper_prepares_in_its_own_folder_of_the_apps_data() {
        let folder = Path::new("/data/danywhere");
        let speech = speech_helper_from(found_in(folder));
        assert!(speech.runs_here);
        assert_eq!(speech.helper, Some(folder.join("danywhere-live-host")));
        // The name every release has used: what is compiled there stays.
        assert_eq!(speech.home, Some(folder.join("sharplight-speech")));
        let place = speech.place.expect("a helper prepares where it runs");
        assert_eq!(place.helper, folder.join("danywhere-live-host"));
        assert_eq!(place.home, folder.join("sharplight-speech"));
        assert_eq!(place.system, "26A123");
    }

    #[test]
    fn a_computer_that_runs_no_sharplight_prepares_nothing_and_lists_no_devices() {
        let speech = speech_helper_from(Found {
            runs_here: false,
            ..found_in(Path::new("/no/such/folder"))
        });
        assert!(!speech.runs_here);
        assert!(speech.place.is_none());
        // No helper is started to ask it.
        assert_eq!(
            speech.devices().get().unwrap_err(),
            "this computer has no speech helper"
        );
        // Where it runs, the helper is asked.
        let found = found_in(Path::new("/no/such/folder"));
        let helper = found.helper.clone().unwrap().display().to_string();
        let error = speech_helper_from(found).devices().get().unwrap_err();
        assert!(error.contains(&helper), "{error}");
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
            own: Arc::default(),
            waiting: Arc::default(),
            tries: Arc::default(),
            devices: Arc::new(HelperDevices::new(None, None)),
        }
    }

    /// A worker that has nothing to do, as the app's once everything is
    /// prepared.
    struct Idle;

    impl danywhere_transcription::speech_prepare::Job for Idle {
        fn due(&self) -> bool {
            false
        }

        fn busy(&self) -> bool {
            false
        }

        fn prepare(&self, _: &dyn Fn() -> bool) -> danywhere_transcription::speech_prepare::RunEnd {
            unreachable!("nothing is due")
        }
    }

    /// [`speech_in`], with the background preparation started, as the app
    /// with a window has it.
    fn speech_with_a_window_in(folder: &Path) -> SpeechHelper {
        let speech = speech_in(folder);
        let _ = speech
            .background
            .set(Background::start(Arc::new(Idle), Timing::APP));
        speech
    }

    /// The devices of a computer whose only one is the CPU, and of one with
    /// a GPU beside it.
    fn devices(with_a_gpu: bool) -> Arc<HelperDevices> {
        use danywhere_transcription::speech_devices::{SpeechDevice, SpeechDeviceKind};
        let device = |provider: &str, kind| SpeechDevice {
            provider: provider.to_string(),
            index: 0,
            name: provider.to_string(),
            kind,
            memory_mb: 8192,
        };
        let mut devices = vec![device("cpu", SpeechDeviceKind::Cpu)];
        if with_a_gpu {
            devices.insert(0, device("vulkan", SpeechDeviceKind::DiscreteGpu));
        }
        Arc::new(HelperDevices::of(devices))
    }

    #[test]
    fn a_model_whose_preparation_is_due_is_pending_only_where_the_app_prepares() {
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("parakeet-ultra-Q8_0.gguf");
        std::fs::write(&model, b"a model").unwrap();
        let of = |speech: SpeechHelper| {
            let host = AppRecognitionHost {
                speech: speech.clone(),
                models: recognition_files(),
            };
            (host.preparation(&model), speech.waiting().clone())
        };
        // A run without a window: nothing prepares it, so the load compiles.
        let headless = speech_in(folder.path());
        assert_eq!(of(headless.clone()), (Preparation::AtLoad, None));
        // The app prepares it, and before all others.
        let app = speech_with_a_window_in(folder.path());
        assert_eq!(of(app.clone()), (Preparation::Pending, Some(model.clone())));
        // Without a GPU nothing is prepared, with or without a window.
        for speech in [headless, app.clone()] {
            let speech = SpeechHelper {
                waiting: Arc::default(),
                devices: devices(false),
                ..speech
            };
            assert_eq!(of(speech), (Preparation::NoGpu, None));
        }
        let with_a_gpu = SpeechHelper {
            devices: devices(true),
            ..app
        };
        assert_eq!(of(with_a_gpu).0, Preparation::Pending);
    }

    #[test]
    fn the_models_page_hears_what_keeps_a_model_or_slows_it_down() {
        let folder = tempfile::tempdir().unwrap();
        let offered = folder.path().join("parakeet-ultra-Q8_0.gguf");
        std::fs::write(&offered, gguf_of("parakeet")).unwrap();
        let own = folder.path().join("my-qwen.gguf");
        std::fs::write(&own, gguf_of("qwen3_asr")).unwrap();
        let app = SpeechHelper {
            devices: devices(true),
            ..speech_with_a_window_in(folder.path())
        };
        assert_eq!(
            app.note_of(&offered, false),
            Some(ModelNote::PreparingForGpu)
        );
        assert_eq!(app.note_of(&offered, true), None, "nobody uses the GPU");
        // A file of the person's own is prepared once something asks for it.
        assert_eq!(app.note_of(&own, false), None);
        app.own.ask(&own);
        assert_eq!(app.note_of(&own, false), Some(ModelNote::PreparingForGpu));
        // Qwen3-ASR on the CPU: slow on x64 alone.
        let slow = (std::env::consts::ARCH == "x86_64").then_some(ModelNote::SlowWithoutGpu);
        assert_eq!(app.note_of(&own, true), slow);
        let without_a_gpu = SpeechHelper {
            devices: devices(false),
            ..app.clone()
        };
        assert_eq!(without_a_gpu.note_of(&own, false), slow);
        assert_eq!(without_a_gpu.note_of(&offered, false), None);
        // Nobody prepares anything in a run without a window.
        assert_eq!(speech_in(folder.path()).note_of(&offered, false), None);

        // The helper refused the file.
        let host = AppRecognitionHost {
            speech: app.clone(),
            models: recognition_files(),
        };
        host.refused(&offered, "no provider loads the model (metal: a; cpu: a)");
        for on_cpu in [false, true] {
            assert_eq!(
                app.note_of(&offered, on_cpu),
                Some(ModelNote::FileUnreadable)
            );
        }
    }

    #[test]
    fn the_model_a_dictation_waits_for_is_prepared_first_then_the_chosen_ones() {
        let file = |model: &str| (model != "deleted").then(|| PathBuf::from(model));
        let chosen = || vec!["a".to_string(), "deleted".to_string(), "b".to_string()];
        assert_eq!(
            urgent_files(None, chosen(), file),
            [PathBuf::from("a"), PathBuf::from("b")]
        );
        assert_eq!(
            urgent_files(Some(PathBuf::from("b")), chosen(), file),
            [PathBuf::from("b"), PathBuf::from("a"), PathBuf::from("b")]
        );
    }

    /// The preview holds its words back until the GPU is prepared; on the CPU
    /// there is nothing to wait for.
    #[test]
    fn the_preview_waits_for_a_preparation_only_on_a_gpu() {
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("nemotron.gguf");
        std::fs::write(&model, b"the preview's model").unwrap();
        let prepared = |with_a_gpu: bool, on_cpu: bool| {
            let speech = SpeechHelper {
                devices: devices(with_a_gpu),
                ..speech_with_a_window_in(folder.path())
            };
            preview_prepared(&speech, on_cpu, &model)
        };
        assert!(!prepared(true, false), "nothing is noted yet");
        assert!(prepared(true, true), "the settings chose the CPU");
        assert!(prepared(false, false), "there is no GPU");
        // A GPU without room for it: the helper runs it on the CPU, and held
        // back until there is room its words might never come.
        let full = SpeechHelper {
            devices: devices(true),
            ..speech_with_a_window_in(folder.path())
        };
        full.tries
            .put_off(PREVIEW_PREPARED, std::time::Instant::now());
        assert!(preview_prepared(&full, false, &model));
    }

    /// A model's file and the name of its marker, as [`recognition_files`]
    /// gives them.
    fn file_and_marker(file: &str, marker: &str) -> (String, String) {
        (file.to_string(), marker.to_string())
    }

    #[test]
    fn every_offered_model_is_prepared_and_known_by_its_file() {
        let mut files = recognition_files();
        files.sort();
        assert_eq!(
            files,
            [
                ("canary-180m-flash-Q8_0.gguf", "canary-180m-flash"),
                ("canary-1b-v2-Q8_0.gguf", "canary-1b-v2"),
                (
                    "nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf",
                    "nemotron-3.5-asr-streaming-0.6b"
                ),
                ("parakeet-ultra-Q8_0.gguf", "parakeet-ultra"),
                (
                    "parakeet-unified-en-0.6b-Q8_0.gguf",
                    "parakeet-unified-en-0.6b"
                ),
                ("whisper-large-v3-turbo-Q8_0.gguf", "whisper-large-v3-turbo"),
                ("whisper-small-Q8_0.gguf", "whisper-small"),
            ]
            .map(|(file, model)| file_and_marker(file, &format!("recognition-{model}")))
        );
    }

    #[test]
    fn a_model_whose_own_stream_runs_in_the_helper_is_prepared_with_its_live_path() {
        // As its row names it.
        let prepared = |catalog_id: &str| PreparedModel {
            key: danywhere_core::recognition::prepared_key(catalog_id),
            model_id: danywhere_core::catalog::app_model_id(catalog_id)
                .expect("the catalog's model"),
        };
        for streams in [
            "parakeet-unified-en-0.6b",
            "nemotron-3.5-asr-streaming-0.6b",
        ] {
            assert!(prepares_live_path(&prepared(streams)), "{streams}");
        }
        // Of the offered models, Nemotron 3.5 and Parakeet Unified stream
        // there; the others transcribe whole recordings only.
        let mut live: Vec<String> = models_to_prepare()
            .into_iter()
            .filter(prepares_live_path)
            .map(|model| model.key)
            .collect();
        live.sort();
        assert_eq!(
            live,
            [
                "recognition-nemotron-3.5-asr-streaming-0.6b",
                "recognition-parakeet-unified-en-0.6b"
            ]
        );
    }

    #[test]
    fn a_model_whose_stream_has_an_update_interval_of_its_own_is_prepared_at_it() {
        let prepared = |catalog_id: &str| PreparedModel {
            key: danywhere_core::recognition::prepared_key(catalog_id),
            model_id: danywhere_core::catalog::app_model_id(catalog_id)
                .expect("the catalog's model"),
        };
        assert_eq!(
            prepared_update_ms(&prepared("parakeet-unified-en-0.6b")),
            Some(1040)
        );
        // At the helper's own: Nemotron, and every other offered model.
        assert_eq!(
            prepared_update_ms(&prepared("nemotron-3.5-asr-streaming-0.6b")),
            None
        );
        for model in models_to_prepare() {
            if model.key != "recognition-parakeet-unified-en-0.6b" {
                assert_eq!(prepared_update_ms(&model), None, "{}", model.key);
            }
        }
        let at_their_own: Vec<(String, u32)> = models_to_prepare()
            .into_iter()
            .filter_map(|model| prepared_update_ms(&model).map(|ms| (model.key, ms)))
            .collect();
        assert_eq!(
            at_their_own,
            [("recognition-parakeet-unified-en-0.6b".to_string(), 1040)]
        );
    }

    #[test]
    fn a_model_counts_as_prepared_once_its_preparation_is_noted() {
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

        assert!(!prepared(&host, &model), "nothing is noted yet");
        let noted = Prepared::now(&place.helper, &model, &place.system).unwrap();
        write_marker(
            &marker_path(&place.home, "recognition-parakeet-ultra"),
            &noted,
        )
        .unwrap();
        assert!(prepared(&host, &model), "the preparation is noted");

        // A model without a marker of its own, and a file that isn't there:
        // what can't be told counts as not prepared.
        let other = folder.path().join("canary-1b-v2-Q8_0.gguf");
        std::fs::write(&other, b"another model").unwrap();
        assert!(!prepared(&host, &other));
        assert!(!prepared(
            &host,
            Path::new("/nowhere/parakeet-ultra-Q8_0.gguf")
        ));

        // A newer file of the model is due again.
        std::fs::write(&model, b"a newer file of the model").unwrap();
        assert!(!prepared(&host, &model));
    }

    /// A GGUF header that names `architecture` and nothing else.
    fn gguf_of(architecture: &str) -> Vec<u8> {
        fn push(out: &mut Vec<u8>, text: &str) {
            out.extend_from_slice(&(text.len() as u64).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
        let mut out = b"GGUF".to_vec();
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&1u64.to_le_bytes());
        push(&mut out, "general.architecture");
        out.extend_from_slice(&8u32.to_le_bytes());
        push(&mut out, architecture);
        out
    }

    #[test]
    fn a_file_of_the_persons_own_is_prepared_once_a_load_asks_for_it() {
        use danywhere_transcription::speech_prepare::{marker_path, write_marker, Prepared};
        let folder = tempfile::tempdir().unwrap();
        let speech = speech_in(folder.path());
        let (place, own) = (speech.place.clone().unwrap(), Arc::clone(&speech.own));
        let model = folder.path().join("my-canary.gguf");
        std::fs::write(&model, gguf_of("canary")).unwrap();
        let host = AppRecognitionHost {
            speech,
            models: recognition_files(),
        };
        assert_eq!(
            host.family(&model).and_then(|family| family.architecture),
            Some("canary".to_string())
        );
        assert!(own.asked().is_empty(), "nobody asked for it yet");
        assert!(!prepared(&host, &model), "nothing is noted yet");
        assert_eq!(own.asked(), std::slice::from_ref(&model));

        let wanted = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let on_the_gpu = Arc::clone(&wanted);
        let recognition = RecognitionPreparation {
            wanted: Arc::new(move || on_the_gpu.load(std::sync::atomic::Ordering::SeqCst)),
            changed: Arc::new(|| {}),
            chosen: Arc::new(Vec::new),
        };
        let items = own_preparations(&own, &recognition);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, file_key(&model));
        assert_eq!(items[0].kind, Kind::OwnFile);
        assert!(!items[0].live);
        assert!((items[0].wanted)());
        // With "Hardware Acceleration" at "CPU" nothing is to be compiled.
        wanted.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(!(items[0].wanted)());
        assert_eq!((items[0].model)(), Some(model.clone()));

        let noted = Prepared::now(&place.helper, &model, &place.system).unwrap();
        write_marker(&marker_path(&place.home, &file_key(&model)), &noted).unwrap();
        assert!(prepared(&host, &model), "the preparation is noted");

        // The helper refuses it all the same: remembered for this file.
        assert!(!host.refuses(&model));
        host.refused(&model, "no provider loads the model (metal: a; cpu: a)");
        assert!(host.refuses(&model));
        assert!(!prepared(&host, &model));
        std::fs::write(&model, [gguf_of("canary"), vec![0; 64]].concat()).unwrap();
        assert!(!host.refuses(&model), "another file in its place");
    }

    #[test]
    fn only_a_file_of_a_family_that_stays_and_that_is_there_is_prepared() {
        let folder = tempfile::tempdir().unwrap();
        let own = OwnFiles::default();
        let model = folder.path().join("my-whisper.gguf");
        std::fs::write(&model, gguf_of("whisper")).unwrap();
        let moonshine = folder.path().join("my-moonshine.gguf");
        std::fs::write(&moonshine, gguf_of("moonshine")).unwrap();
        own.ask(&model);
        own.ask(&moonshine);
        own.ask(Path::new("/nowhere/gone.gguf"));
        let recognition = RecognitionPreparation {
            wanted: Arc::new(|| true),
            changed: Arc::new(|| {}),
            chosen: Arc::new(Vec::new),
        };
        let items = own_preparations(&own, &recognition);
        assert_eq!(
            items.len(),
            1,
            "a family that stays, and a file that is there"
        );
        assert_eq!(items[0].key, file_key(&model));
        assert!((items[0].wanted)());
    }

    #[test]
    fn another_quantization_of_a_model_that_streams_is_prepared_as_the_model_is() {
        let folder = tempfile::tempdir().unwrap();
        let own = OwnFiles::default();
        for (file, head) in [
            ("parakeet-unified-en-0.6b-Q4_K_M.gguf", "rnnt"),
            ("nemotron-3.5-asr-streaming-0.6b-Q4_K_M.gguf", "rnnt"),
            ("parakeet-ultra-Q4_K_M.gguf", "tdt"),
        ] {
            let path = folder.path().join(file);
            let mut header = gguf_of("parakeet");
            // A second key: the head.
            header[16..24].copy_from_slice(&2u64.to_le_bytes());
            for (text, kind) in [("stt.parakeet.head_kind", Some(8u32)), (head, None)] {
                header.extend_from_slice(&(text.len() as u64).to_le_bytes());
                header.extend_from_slice(text.as_bytes());
                if let Some(kind) = kind {
                    header.extend_from_slice(&kind.to_le_bytes());
                }
            }
            std::fs::write(&path, header).unwrap();
            own.ask(&path);
        }
        let recognition = RecognitionPreparation {
            wanted: Arc::new(|| true),
            changed: Arc::new(|| {}),
            chosen: Arc::new(Vec::new),
        };
        let prepared: Vec<(bool, Option<u32>)> = own_preparations(&own, &recognition)
            .iter()
            .map(|item| (item.live, item.update_ms))
            .collect();
        // In the order of their names: Nemotron 3.5, Parakeet Ultra, Parakeet
        // Unified.
        assert_eq!(prepared, [(true, None), (false, None), (true, Some(1040))]);
    }

    #[test]
    fn a_build_without_the_helper_says_so_and_takes_no_model() {
        let folder = tempfile::tempdir().unwrap();
        let mut speech = speech_in(folder.path());
        speech.helper = None;
        speech.place = None;
        let host = AppRecognitionHost {
            speech: speech.clone(),
            models: recognition_files(),
        };
        assert!(!host.has_helper());
        assert!(!prepared(
            &host,
            Path::new("/nowhere/parakeet-ultra-Q8_0.gguf")
        ));

        // The recognition is there all the same and says why it can't.
        let recognition = sharplight_recognition(&speech);
        assert_eq!(
            recognition.check(Path::new("/nowhere/parakeet-ultra-Q8_0.gguf")),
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
