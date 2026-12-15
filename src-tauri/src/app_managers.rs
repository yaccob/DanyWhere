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
use danywhere_core::recognition::{
    Computer, FileFamily, PreparedModel, RecognitionHost, SharplightRecognition, Switch,
};
use danywhere_core::server_choice::{ChosenServer, ChosenStreams};
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::speech_program::{
    self, SpeechProgram, WorkerRow, WorkerUnavailable, SPEECH_WORKER, SPEECH_WORKER_ENV,
};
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
use danywhere_transcription::speech_devices::HelperDevices;
use danywhere_transcription::speech_host::HostEngine;
use danywhere_transcription::speech_prepare::own_files::{file_key, OwnFiles};
use danywhere_transcription::speech_prepare::{
    Background, HelperJob, Item, Kind, Place, Standing, Timing,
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
/// helper Sharplight recognizes whole recordings in, in a headless run too,
/// and identifies the spoken language for Auto with the identifier among
/// `models`.
pub fn transcription_host(
    app: &AppHandle,
    paths: &AppPaths,
    speech: &SpeechHelper,
    models: &Arc<ModelManager>,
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
        language: language_identifier(speech, models),
    }
}

/// The speech helper's identifier of the spoken language for Auto
/// (`danywhere_transcription::language_detection::identifier`), in a process
/// of the helper of its own: on a computer that runs the helper, in a build
/// that has it. Tells `models` so, which then keeps the helper's identifier
/// on disk instead of transcribe.cpp's detector. `None` elsewhere, and while
/// the worker in Rust is the program, which knows no such request: there
/// transcribe.cpp's detector identifies, as before.
pub fn language_identifier(
    speech: &SpeechHelper,
    models: &Arc<ModelManager>,
) -> Option<Arc<dyn LanguageIdentifier>> {
    let helper = speech
        .helper
        .clone()
        .filter(|_| speech.runs_here && speech.kind == SpeechProgram::Helper)?;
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
/// before it would ask transcribe.cpp's until its next model download. A
/// while after the start, and again after a failure (`IDENTIFIER_TRIES`).
pub fn fetch_due_language_identifier(models: &Arc<ModelManager>) {
    let models = Arc::clone(models);
    let spawned = std::thread::Builder::new()
        .name("language-identifier".to_string())
        .spawn(move || {
            fetch_after(&IDENTIFIER_TRIES, std::thread::sleep, || {
                tauri::async_runtime::block_on(models.fetch_due_language_identifier())
            })
        });
    if let Err(error) = spawned {
        log::error!("Cannot look for the speech helper's language detector: {error}");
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
    program_locations(LIVE_HOST, os, env, bundled)
}

/// Where the speech worker `danywhere-speech-worker` may be on `os`, in the
/// order DanyWhere looks: [`SPEECH_WORKER_ENV`] (`env`, for trying one in
/// Dev), then its folder among the app's resources (`bundled`), as for the
/// helper ([`live_host_locations`]). No package holds one yet.
pub fn speech_worker_locations(
    os: &str,
    env: Option<PathBuf>,
    bundled: Option<&Path>,
) -> Vec<PathBuf> {
    program_locations(SPEECH_WORKER, os, env, bundled)
}

/// Where the program `name` may be on `os`: the path `env` names, then the
/// file `name` in the folder `bundled`.
fn program_locations(
    name: &str,
    os: &str,
    env: Option<PathBuf>,
    bundled: Option<&Path>,
) -> Vec<PathBuf> {
    let file = if os == "windows" {
        format!("{name}.exe")
    } else {
        name.to_string()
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

/// The program that holds the speech models on this computer, for both of
/// its uses: the preview beside a dictation's model ([`live_preview`]) and
/// the recognition of whole recordings ([`sharplight_recognition`]). Each use
/// has a process of its own; they share the program, its Sharplight folder
/// and its preparation in the background. The program is the helper
/// `danywhere-live-host`, or, where `danywhere_core::speech_program` says
/// so, the worker `danywhere-speech-worker`, which speaks the same protocol.
#[derive(Clone)]
pub struct SpeechHelper {
    /// This computer runs a Sharplight helper at all
    /// (`local_llm::engine::runs_here`: no Intel Mac, an x86_64 processor
    /// with the instructions the helpers are built for).
    runs_here: bool,
    /// Which of the two programs [`SpeechHelper::helper`] is.
    kind: SpeechProgram,
    /// Why the helper is the program although the setting
    /// `speech_worker_in_rust` asks for the worker.
    worker_unavailable: Option<WorkerUnavailable>,
    /// This build has a worker, whichever program was chosen.
    worker_here: bool,
    /// The program found at startup, if this build has one of that kind.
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
    /// The model files in use that the core's tables don't name, which the
    /// helper is prepared for as well
    /// (`danywhere_core::recognition::switch_of_file`).
    own: Arc<OwnFiles>,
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

    /// What the row of the setting `speech_worker_in_rust` says while the
    /// setting is `wanted` (`danywhere_core::speech_program::row`).
    pub fn row(&self, wanted: bool) -> WorkerRow {
        speech_program::row(wanted, self.kind, self.worker_here, self.runs_here)
    }

    /// The compute devices the speech helper sees: what tells whether this
    /// computer has a GPU for speech, without transcribe.cpp.
    pub fn devices(&self) -> &Arc<HelperDevices> {
        &self.devices
    }
}

/// What [`speech_helper`] found on this computer and was told by the
/// settings.
struct Found {
    /// The helper `danywhere-live-host`, if this build has one.
    helper: Option<PathBuf>,
    /// The worker `danywhere-speech-worker`, if this build has one.
    worker: Option<PathBuf>,
    /// The setting `speech_worker_in_rust`.
    worker_wanted: bool,
    /// The app's data folder.
    data: Option<PathBuf>,
    /// This computer runs a Sharplight helper at all.
    runs_here: bool,
    /// The system's build, which a preparation is noted for.
    system: String,
}

/// The speech helper of what was found: the program the core's rule names
/// (`danywhere_core::speech_program::choose`), its Sharplight folder, and
/// where it prepares on a computer that runs it.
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

fn speech_helper_from(found: Found) -> SpeechHelper {
    let worker_here = found.worker.is_some();
    // Always the helper's, whichever program holds the speech models: it is
    // in every package (the worker in Rust is a trial in none) and the one
    // whose `--info` lists the devices for the app.
    let devices = Arc::new(HelperDevices::new(
        found.helper.clone().filter(|_| found.runs_here),
        found
            .data
            .as_deref()
            .map(|data| data.join(speech_program::HELPER_HOME)),
    ));
    let chosen = speech_program::choose(
        found.worker_wanted,
        found.helper,
        found.worker,
        found.data.as_deref(),
    );
    let place = chosen
        .program
        .clone()
        .zip(chosen.home.clone())
        .filter(|_| found.runs_here)
        .map(|(helper, home)| Place {
            helper,
            home,
            system: found.system,
        });
    SpeechHelper {
        runs_here: found.runs_here,
        kind: chosen.kind,
        worker_unavailable: chosen.worker_unavailable,
        worker_here,
        helper: chosen.program,
        home: chosen.home,
        place,
        background: Arc::new(OnceLock::new()),
        own: Arc::default(),
        devices,
    }
}

/// Looks for the helper ([`live_host_locations`]) and for the worker
/// ([`speech_worker_locations`]), reads the setting `speech_worker_in_rust`
/// from `settings` and says in the log which program holds the speech
/// models. The setting is read here and nowhere else, so that the windowed
/// app and a headless run can't differ in it; it applies from the app's
/// next start.
pub fn speech_helper(paths: &AppPaths, settings: &dyn SettingsFile) -> SpeechHelper {
    use danywhere_core::env_vars::env_var_os;
    let found_at = |places: &[PathBuf]| places.iter().find(|place| place.is_file()).cloned();
    let bundled = paths.resource(LIVE_HOST).ok();
    let helper_places = live_host_locations(
        std::env::consts::OS,
        env_var_os(LIVE_HOST_ENV).map(PathBuf::from),
        bundled.as_deref(),
    );
    let bundled = paths.resource(SPEECH_WORKER).ok();
    let worker_places = speech_worker_locations(
        std::env::consts::OS,
        env_var_os(SPEECH_WORKER_ENV).map(PathBuf::from),
        bundled.as_deref(),
    );
    let speech = speech_helper_from(Found {
        helper: found_at(&helper_places),
        worker: found_at(&worker_places),
        worker_wanted: danywhere_core::settings::load(settings).speech_worker_in_rust,
        data: paths.data_dir().ok(),
        runs_here: crate::local_llm::engine::runs_here(),
        system: crate::local_llm::prepare::os_build(),
    });
    match (&speech.helper, speech.kind) {
        (Some(program), SpeechProgram::Worker) => log::info!(
            "Live preview: the speech worker in Rust holds the speech models: {}",
            program.display()
        ),
        (Some(program), SpeechProgram::Helper) => {
            log::info!("Live preview: its helper is {}", program.display())
        }
        (None, _) => log::info!(
            "Live preview: this build has no helper (looked at {helper_places:?}); only a \
             streaming model shows words"
        ),
    }
    if let Some(reason) = speech.worker_unavailable {
        log::info!(
            "Live preview: the speech worker in Rust was asked for and isn't used \
             ({reason:?}; looked at {worker_places:?})"
        );
    }
    speech
}

/// The models Sharplight recognizes whole recordings with on `computer`,
/// each with the setting that hands it over, and so prepares it: the
/// table's models (`danywhere_core::recognition::models_to_prepare`) and
/// Whisper's (`whisper_to_prepare`).
fn recognition_to_prepare(computer: Computer) -> Vec<(PreparedModel, Switch)> {
    let measured = danywhere_core::recognition::models_to_prepare(computer)
        .into_iter()
        .map(|model| (model, Switch::Measured));
    let whisper = danywhere_core::recognition::whisper_to_prepare(computer)
        .into_iter()
        .map(|model| (model, Switch::Whisper));
    measured.chain(whisper).collect()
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

/// The models of [`recognition_to_prepare`] on `computer`: the name of each
/// one's file, and the name of its marker among the helper's preparations.
fn recognition_files(computer: Computer) -> Vec<(String, String)> {
    recognition_to_prepare(computer)
        .into_iter()
        .filter_map(|(model, _)| {
            let file = model.model_id.rsplit('/').next()?;
            Some((file.to_string(), model.key))
        })
        .collect()
}

/// The name of the marker of the model file `model` among `models`
/// ([`recognition_files`]), by the file's name; `None` for a file the core's
/// tables don't name, whose marker its path names ([`file_key`]).
fn tables_marker<'a>(models: &'a [(String, String)], model: &Path) -> Option<&'a str> {
    let name = model.file_name().and_then(|name| name.to_str());
    models
        .iter()
        .find(|(file, _)| Some(file.as_str()) == name)
        .map(|(_, key)| key.as_str())
}

/// The preparations of the model files in use that the core's tables don't
/// name (`own`), on `computer`, each while the setting that hands its family
/// over is on. A file whose own stream runs in the helper, another
/// quantization of such a model, is prepared as that model is.
fn own_preparations(
    own: &OwnFiles,
    computer: Computer,
    recognition: &RecognitionPreparation,
) -> Vec<Item> {
    own.asked()
        .into_iter()
        .filter_map(|file| {
            let family = own.family(&file)?;
            let switch = danywhere_core::recognition::switch_of_file(None, &family, computer)?;
            let model = file
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(danywhere_core::catalog::model_with_file);
            let live = danywhere_core::recognition::streams_in_helper(model);
            let wanted = Arc::clone(&recognition.wanted);
            let prepared = Arc::clone(&recognition.prepared);
            Some(Item {
                key: file_key(&file),
                kind: Kind::OwnFile,
                model: Box::new(move || file.is_file().then(|| file.clone())),
                wanted: Box::new(move || wanted(switch)),
                live,
                update_ms: danywhere_core::recognition::own_stream_update_ms(model)
                    .filter(|_| live),
                on_prepared: Box::new(move || prepared()),
            })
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

impl AppRecognitionHost {
    /// How the model file `model` stands with the helper, and whether the
    /// core's tables name it; `None` where nothing can be told.
    fn standing(&self, model: &Path) -> Option<(Standing, bool)> {
        let place = self.speech.place.as_ref()?;
        match tables_marker(&self.models, model) {
            Some(key) => Some((place.standing(key, model)?, true)),
            None => Some((place.standing(&file_key(model), model)?, false)),
        }
    }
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
        match self.standing(model) {
            Some((Standing::Prepared, _)) => true,
            Some((Standing::Due, named)) => {
                // Whoever asks while it is due sets the preparation going;
                // the worker runs it only while the setting is on. Until it
                // is noted, the transcription worker holds the model.
                if !named {
                    self.speech.own.ask(model);
                }
                self.speech.nudge();
                false
            }
            // A file the helper refused, and what can't be told, stays with
            // the worker.
            Some((Standing::Refused(_), _)) | None => false,
        }
    }

    fn family(&self, model: &Path) -> Option<FileFamily> {
        self.speech.own.family(model)
    }

    fn refuses(&self, model: &Path) -> bool {
        matches!(self.standing(model), Some((Standing::Refused(_), _)))
    }

    fn refused(&self, model: &Path, reason: &str) {
        if let Some(place) = &self.speech.place {
            let key = tables_marker(&self.models, model)
                .map(str::to_string)
                .unwrap_or_else(|| file_key(model));
            place.refuse(&key, model, reason);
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
    own: Arc<OwnFiles>,
}

/// What the preparation of the models Sharplight recognizes whole recordings
/// with asks and tells the app.
pub struct RecognitionPreparation {
    /// Whether the setting that hands a model over is on:
    /// `recognition_through_sharplight` for the table's models,
    /// `whisper_through_sharplight` for Whisper's.
    pub wanted: Arc<dyn Fn(Switch) -> bool + Send + Sync>,
    /// A model's preparation is noted: Sharplight takes it from its next
    /// load on.
    pub prepared: Arc<dyn Fn() + Send + Sync>,
    /// The models the settings chose when the app started
    /// (`danywhere_core::recognition::chosen_models`): a file among them that
    /// the core's tables don't name is prepared as well, so that the first
    /// dictation after an update doesn't wait for it. One chosen later is
    /// asked for by its first load.
    pub chosen: Vec<String>,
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
            kind: Kind::Preview,
            model: Box::new(move || preview_model(&models)),
            wanted: Box::new(wanted),
            live: true,
            // The preview's process streams at the helper's own interval.
            update_ms: None,
            on_prepared: Box::new(|| {}),
        }];
        // … and each model Sharplight recognizes whole recordings with
        // here, without its live path unless its own stream runs there,
        // while its own setting is on.
        for (model, switch) in recognition_to_prepare(Computer::this()) {
            let models = Arc::clone(&self.models);
            let wanted = Arc::clone(&recognition.wanted);
            let prepared = Arc::clone(&recognition.prepared);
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
                wanted: Box::new(move || wanted(switch)),
                live,
                update_ms,
                on_prepared: Box::new(move || prepared()),
            });
        }
        // … and the files in use that the tables don't name: those the
        // settings chose, and what a load asks for later.
        let tables = recognition_files(Computer::this());
        for model in &recognition.chosen {
            if let Ok(file) = self.models.get_model_path(model) {
                if tables_marker(&tables, &file).is_none() {
                    self.own.ask(&file);
                }
            }
        }
        let own = self.own;
        let job = HelperJob {
            place,
            busy: Box::new(busy),
            items,
            own: Box::new(move || own_preparations(&own, Computer::this(), &recognition)),
            failed: Default::default(),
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
    let engine = Arc::new(
        HostEngine::new(
            speech.helper.clone().unwrap_or_default(),
            speech.home.clone(),
        )
        .streams_on_cpu_when(move || {
            danywhere_transcription::speech_devices::helper_on_cpu(
                danywhere_core::settings::load(&*settings).transcribe_accelerator,
                danywhere_transcription::speech_devices::gpu_disabled_for_host(),
            )
        }),
    );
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
        place: speech.place.clone(),
        models: Arc::clone(models),
        background: Arc::clone(&speech.background),
        own: Arc::clone(&speech.own),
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

/// The app's link to a Sharplight server
/// (`danywhere_transcription::sharplight_client`). It asks nothing until the
/// settings choose a Sharplight server.
pub fn sharplight_client() -> SharplightClient {
    SharplightClient::start()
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
pub fn server_recognition(
    server: &ServerClient,
    sharplight: &SharplightClient,
) -> Arc<ServerRecognition> {
    let chosen = ChosenServer::new(vec![
        (
            Arc::new(server.runs()) as Arc<dyn danywhere_core::recognition::RunEngine>,
            Arc::new(server.clone()) as Arc<dyn danywhere_core::speech_server::ServerLink>,
        ),
        (Arc::new(sharplight.runs()), Arc::new(sharplight.clone())),
    ]);
    Arc::new(chosen.recognition())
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

    // Which program holds the speech models
    // (`danywhere_core::speech_program`).

    #[test]
    fn the_speech_worker_is_looked_for_in_the_environment_then_in_its_folder_inside_the_app() {
        let env = PathBuf::from("/tmp/try/danywhere-speech-worker");
        let bundled =
            Path::new("/Applications/DanyWhere.app/Contents/Resources/danywhere-speech-worker");
        assert_eq!(
            speech_worker_locations("macos", Some(env.clone()), Some(bundled)),
            vec![env, bundled.join("danywhere-speech-worker")]
        );
        let bundled = Path::new("C:/Program Files/DanyWhere/danywhere-speech-worker");
        assert_eq!(
            speech_worker_locations("windows", None, Some(bundled)),
            vec![bundled.join("danywhere-speech-worker.exe")]
        );
        // An empty variable names none, and a build without resources has
        // none.
        assert_eq!(
            speech_worker_locations("macos", Some(PathBuf::new()), None),
            Vec::<PathBuf>::new()
        );
    }

    /// What [`speech_helper`] found in `folder`: a helper, a worker when
    /// `worker` says so, on a computer that runs them.
    fn found_in(folder: &Path, worker: bool, worker_wanted: bool) -> Found {
        Found {
            helper: Some(folder.join("danywhere-live-host")),
            worker: worker.then(|| folder.join("danywhere-speech-worker")),
            worker_wanted,
            data: Some(folder.to_path_buf()),
            runs_here: true,
            system: "26A123".to_string(),
        }
    }

    #[test]
    fn with_the_setting_off_the_speech_helper_is_what_it_always_was() {
        let folder = Path::new("/data/danywhere");
        // In a build with a worker and in one without.
        for worker in [true, false] {
            let speech = speech_helper_from(found_in(folder, worker, false));
            assert!(speech.runs_here);
            assert_eq!(speech.helper, Some(folder.join("danywhere-live-host")));
            assert_eq!(speech.home, Some(folder.join("sharplight-speech")));
            let place = speech.place.expect("a helper prepares where it runs");
            assert_eq!(place.helper, folder.join("danywhere-live-host"));
            assert_eq!(place.home, folder.join("sharplight-speech"));
            assert_eq!(place.system, "26A123");
            assert_eq!(speech.kind, SpeechProgram::Helper);
            assert_eq!(speech.worker_unavailable, None);
        }
    }

    #[test]
    fn with_the_setting_on_the_worker_is_started_and_prepared_with_a_folder_of_its_own() {
        let folder = Path::new("/data/danywhere");
        let speech = speech_helper_from(found_in(folder, true, true));
        assert_eq!(speech.kind, SpeechProgram::Worker);
        assert_eq!(speech.worker_unavailable, None);
        assert_eq!(speech.helper, Some(folder.join("danywhere-speech-worker")));
        assert_eq!(speech.home, Some(folder.join("sharplight-speech-worker")));
        // What prepares is the worker too, and it notes it in its own folder.
        let place = speech.place.expect("a worker prepares where it runs");
        assert_eq!(place.helper, folder.join("danywhere-speech-worker"));
        assert_eq!(place.home, folder.join("sharplight-speech-worker"));
    }

    #[test]
    fn asked_for_in_a_build_without_a_worker_the_helper_runs_and_the_reason_is_kept() {
        let folder = Path::new("/data/danywhere");
        let speech = speech_helper_from(found_in(folder, false, true));
        assert_eq!(speech.kind, SpeechProgram::Helper);
        assert_eq!(speech.helper, Some(folder.join("danywhere-live-host")));
        assert_eq!(speech.home, Some(folder.join("sharplight-speech")));
        assert_eq!(
            speech.worker_unavailable,
            Some(WorkerUnavailable::NotInThisBuild)
        );
    }

    #[test]
    fn a_computer_that_runs_no_sharplight_prepares_nothing_whatever_the_setting() {
        let folder = Path::new("/data/danywhere");
        for worker_wanted in [false, true] {
            let speech = speech_helper_from(Found {
                runs_here: false,
                ..found_in(folder, true, worker_wanted)
            });
            assert!(!speech.runs_here);
            assert!(speech.place.is_none(), "wanted: {worker_wanted}");
        }
    }

    #[test]
    fn the_settings_row_is_asked_with_what_was_found_and_chosen_at_startup() {
        let folder = Path::new("/data/danywhere");
        // No worker in the build: the row says so, on or off.
        let without = speech_helper_from(found_in(folder, false, false));
        assert_eq!(without.row(false), WorkerRow::NotInThisBuild);
        assert_eq!(without.row(true), WorkerRow::NotInThisBuild);
        // Started with the helper in a build with a worker.
        let helper = speech_helper_from(found_in(folder, true, false));
        assert_eq!(helper.row(false), WorkerRow::Nothing);
        assert_eq!(helper.row(true), WorkerRow::WorkerAtNextStart);
        // Started with the worker.
        let worker = speech_helper_from(found_in(folder, true, true));
        assert_eq!(worker.row(true), WorkerRow::Worker);
        assert_eq!(worker.row(false), WorkerRow::HelperAtNextStart);
        // A computer that runs neither.
        let nowhere = speech_helper_from(Found {
            runs_here: false,
            ..found_in(folder, true, true)
        });
        assert_eq!(nowhere.row(true), WorkerRow::NotThisComputer);
    }

    #[test]
    fn the_devices_come_from_the_helper_and_only_where_it_runs() {
        let found = |runs_here, worker_wanted| {
            speech_helper_from(Found {
                helper: Some(PathBuf::from("/no/such/danywhere-live-host")),
                worker: Some(PathBuf::from("/no/such/danywhere-speech-worker")),
                worker_wanted,
                data: None,
                runs_here,
                system: String::new(),
            })
        };
        // Where no helper runs, none is started.
        assert_eq!(
            found(false, false).devices().get().unwrap_err(),
            "this computer has no speech helper"
        );
        // Where it runs, the helper is asked, also when the worker holds
        // the speech models.
        for worker_wanted in [false, true] {
            let error = found(true, worker_wanted).devices().get().unwrap_err();
            assert!(error.contains("/no/such/danywhere-live-host"), "{error}");
        }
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
            kind: SpeechProgram::Helper,
            worker_unavailable: None,
            worker_here: false,
            helper: Some(helper.clone()),
            home: Some(home.clone()),
            place: Some(Place {
                helper,
                home,
                system: "26A123".to_string(),
            }),
            background: Arc::new(OnceLock::new()),
            own: Arc::default(),
            devices: Arc::new(HelperDevices::new(None, None)),
        }
    }

    /// A model's file and the name of its marker, as [`recognition_files`]
    /// gives them.
    fn file_and_marker(file: &str, marker: &str) -> (String, String) {
        (file.to_string(), marker.to_string())
    }

    #[test]
    fn the_rules_models_are_known_by_their_files_on_their_computer() {
        let measured = [
            file_and_marker("parakeet-ultra-Q8_0.gguf", "recognition-parakeet-ultra"),
            file_and_marker("canary-1b-v2-Q8_0.gguf", "recognition-canary-1b-v2"),
            file_and_marker(
                "canary-180m-flash-Q8_0.gguf",
                "recognition-canary-180m-flash",
            ),
        ];
        // DanyWhere: on Apple silicon, and on Windows and Linux on x64 since
        // 357 c; not on an Intel Mac, which has no rows.
        let intel_mac = Computer {
            os: "macos",
            arch: "x86_64",
        };
        for (os, arch) in [
            ("macos", "aarch64"),
            ("windows", "x86_64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
        ] {
            for model in &measured {
                assert!(
                    recognition_files(Computer { os, arch }).contains(model),
                    "{model:?} {os} {arch}"
                );
            }
        }
        for model in &measured {
            assert!(!recognition_files(intel_mac).contains(model), "{model:?}");
        }
    }

    #[test]
    fn whispers_models_are_known_by_their_files_wherever_the_helper_runs() {
        let whisper = [
            file_and_marker(
                "whisper-large-v3-turbo-Q8_0.gguf",
                "recognition-whisper-large-v3-turbo",
            ),
            file_and_marker("whisper-small-Q8_0.gguf", "recognition-whisper-small"),
        ];
        for (os, arch) in [
            ("macos", "aarch64"),
            ("windows", "x86_64"),
            ("linux", "x86_64"),
        ] {
            let files = recognition_files(Computer { os, arch });
            for model in &whisper {
                assert!(files.contains(model), "{os} {arch}: {model:?} in {files:?}");
            }
        }
    }

    #[test]
    fn each_model_is_prepared_while_its_own_setting_is_on() {
        // The setting of each model's entry is what the preparation asks
        // before it starts the helper for that model.
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        let waits_for: Vec<(String, Switch)> = recognition_to_prepare(apple)
            .into_iter()
            .map(|(model, switch)| (model.key, switch))
            .collect();
        assert_eq!(
            waits_for,
            vec![
                ("recognition-parakeet-ultra".to_string(), Switch::Measured),
                ("recognition-canary-1b-v2".to_string(), Switch::Measured),
                (
                    "recognition-canary-180m-flash".to_string(),
                    Switch::Measured
                ),
                (
                    "recognition-nemotron-3.5-asr-streaming-0.6b".to_string(),
                    Switch::Measured
                ),
                (
                    "recognition-parakeet-unified-en-0.6b".to_string(),
                    Switch::Measured
                ),
                (
                    "recognition-whisper-large-v3-turbo".to_string(),
                    Switch::Whisper
                ),
                ("recognition-whisper-small".to_string(), Switch::Whisper),
            ]
        );
        // DanyWhere: the same on Windows and Linux since 357 c.
        for (os, arch) in [
            ("windows", "x86_64"),
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "aarch64"),
        ] {
            assert_eq!(
                recognition_to_prepare(Computer { os, arch }),
                recognition_to_prepare(apple),
                "{os} {arch}"
            );
        }
        // Elsewhere only Whisper's, which wait for Whisper's setting alone.
        let intel_mac = Computer {
            os: "macos",
            arch: "x86_64",
        };
        assert!(recognition_to_prepare(intel_mac)
            .iter()
            .all(|(_, switch)| *switch == Switch::Whisper));
        assert_eq!(recognition_to_prepare(intel_mac).len(), 2);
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
        // Of the models prepared on Apple silicon, Nemotron 3.5 and Parakeet
        // Unified stream there; the others transcribe whole recordings only.
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        let live: Vec<String> = recognition_to_prepare(apple)
            .into_iter()
            .filter(|(model, _)| prepares_live_path(model))
            .map(|(model, _)| model.key)
            .collect();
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
        // At the helper's own: Nemotron, and every model of this computer.
        assert_eq!(
            prepared_update_ms(&prepared("nemotron-3.5-asr-streaming-0.6b")),
            None
        );
        for (model, _) in recognition_to_prepare(Computer::this()) {
            if model.key != "recognition-parakeet-unified-en-0.6b" {
                assert_eq!(prepared_update_ms(&model), None, "{}", model.key);
            }
        }
        // Of the models prepared on Apple silicon, Parakeet Unified alone,
        // at 1040 ms.
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        let at_their_own: Vec<(String, u32)> = recognition_to_prepare(apple)
            .into_iter()
            .filter_map(|(model, _)| prepared_update_ms(&model).map(|ms| (model.key, ms)))
            .collect();
        assert_eq!(
            at_their_own,
            [("recognition-parakeet-unified-en-0.6b".to_string(), 1040)]
        );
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
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        let host = AppRecognitionHost {
            speech,
            models: recognition_files(apple),
        };
        assert_eq!(
            host.family(&model).and_then(|family| family.architecture),
            Some("canary".to_string())
        );
        assert!(own.asked().is_empty(), "nobody asked for it yet");
        assert!(!host.prepared(&model), "nothing is noted yet");
        assert_eq!(own.asked(), [model.clone()]);

        let asks = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&asks);
        let recognition = RecognitionPreparation {
            wanted: Arc::new(move |switch| {
                seen.lock().unwrap().push(switch);
                true
            }),
            prepared: Arc::new(|| {}),
            chosen: Vec::new(),
        };
        let items = own_preparations(&own, apple, &recognition);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, file_key(&model));
        assert_eq!(items[0].kind, Kind::OwnFile);
        assert!(!items[0].live);
        assert!((items[0].wanted)());
        assert_eq!(*asks.lock().unwrap(), [Switch::Measured]);
        assert_eq!((items[0].model)(), Some(model.clone()));

        let noted = Prepared::now(&place.helper, &model, &place.system).unwrap();
        write_marker(&marker_path(&place.home, &file_key(&model)), &noted).unwrap();
        assert!(host.prepared(&model), "the preparation is noted");

        // The helper refuses it all the same: remembered for this file.
        assert!(!host.refuses(&model));
        host.refused(&model, "no provider loads the model (metal: a; cpu: a)");
        assert!(host.refuses(&model));
        assert!(!host.prepared(&model));
        std::fs::write(&model, [gguf_of("canary"), vec![0; 64]].concat()).unwrap();
        assert!(!host.refuses(&model), "another file in its place");
    }

    #[test]
    fn a_whisper_file_of_the_persons_own_is_prepared_with_whispers_setting_alone() {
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
            wanted: Arc::new(|switch| switch == Switch::Whisper),
            prepared: Arc::new(|| {}),
            chosen: Vec::new(),
        };
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        let items = own_preparations(&own, apple, &recognition);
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
            wanted: Arc::new(|_| true),
            prepared: Arc::new(|| {}),
            chosen: Vec::new(),
        };
        let apple = Computer {
            os: "macos",
            arch: "aarch64",
        };
        let prepared: Vec<(bool, Option<u32>)> = own_preparations(&own, apple, &recognition)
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
