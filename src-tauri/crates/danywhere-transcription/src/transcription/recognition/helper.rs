//! The speech helper on Sharplight as the engine that holds the dictation's
//! model: its loads with their limit, letting it go, and what a model reads
//! as while the helper holds it. The rules are told in `recognition`.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, TryLockError};
use std::thread;
use std::time::Duration;

use log::warn;

use super::{lock, Held, LOAD_LIMIT};
use crate::engine_supervisor::{LoadSpec, LoadedInfo};
use crate::engine_types::{Accelerator, Capabilities};
use crate::model_capabilities::{CapabilityProber, GgufHeaderProber};
use crate::transcription::TranscriptionManager;
use danywhere_core::model_spec::ModelInfo;
use danywhere_core::recognition::{
    Engine, LoadRequest, Loaded, SharplightRecognition, Switches, Wish,
};

/// How long the helper may take to load a model the settings hand it: the
/// rule admits a model only once the helper is prepared for it, so this load
/// compiles nothing. A helper that hangs keeps a dictation waiting this long
/// and no longer before the worker loads the model, and a run that has to
/// start the helper again gives the model the same (`speech_host::whole`).
///
/// Measured on an M1 Pro: a prepared model loads in 0.4 s (Parakeet Ultra)
/// to 2.8 s (Whisper Large v3 Turbo, the computer busy), one the helper
/// isn't prepared for in 8 to 10 s. The limit is seven times the longest of
/// the first and twice the longest of the second, so that a load which has
/// to compile once more still counts as one that worked. No shorter: two
/// loads in a row that miss it leave everything to the worker until the app
/// starts again.
pub(super) const PREPARED_LOAD_LIMIT: Duration = Duration::from_secs(20);

/// The longest piece the helper is asked to run: nine minutes of 16 kHz
/// audio. It ends its process on a frame of ten minutes or more, header
/// included, so a longer piece would go to the worker without asking. No
/// recording comes as one: whatever the engine that holds the model takes no
/// more of is cut ([`TranscriptionManager::whole_limits`]).
pub(super) const MAX_RUN_SAMPLES: usize = 16_000 * 60 * 9;

/// The catalog's family of the models Sharplight decodes with a prompt (the
/// word lists) and, as whisper.cpp does out of the box, with a second try
/// at what looks failed.
pub(super) const WHISPER: &str = "whisper";

impl TranscriptionManager {
    /// The helper's part of a load, in its turn: `None` when the rule leaves
    /// the model with the worker or the helper didn't load it.
    pub(super) fn load_in_sharplight(
        &self,
        model_id: &str,
        model: &ModelInfo,
        spec: &LoadSpec,
        pinned: bool,
    ) -> Option<LoadedInfo> {
        let recognition = self.host.recognition.as_ref()?;
        let (wish, limit) = match *lock(&self.sharplight.forced) {
            // Nothing says the helper is prepared for a model it is named
            // for.
            Some(engine) => (Wish::Forced(engine), LOAD_LIMIT),
            // The rule hands over a model the helper is prepared for, and
            // one only Sharplight reads, whose load may compile first.
            None => (
                Wish::Settings(Switches::stored(&self.stored_settings())),
                if recognition.prepared(&spec.path) {
                    PREPARED_LOAD_LIMIT
                } else {
                    LOAD_LIMIT
                },
            ),
        };
        let catalog_id = danywhere_core::catalog::catalog_id(model_id);
        if recognition.engine_for(wish, catalog_id, &spec.path, pinned) != Engine::Sharplight {
            return None;
        }
        // DanyWhere: the model this file is, also in another quantization or
        // under another name: what was measured of it holds for this file.
        let catalog_id =
            catalog_id.or_else(|| crate::speech_prepare::own_files::model_of(&spec.path));
        // Only one engine holds a model: the worker's has gone before the
        // helper loads.
        self.worker.unload().wait();
        let request = LoadRequest {
            model: spec.path.clone(),
            cpu_only: spec.backend == Accelerator::Cpu,
            // DanyWhere: a model whose own stream writes the text streams
            // here too, so its live path is warmed up with it.
            live: danywhere_core::recognition::streams_in_helper(catalog_id),
        };
        match recognition.engine().load(&request, limit) {
            Ok(loaded) => {
                let info = sharplight_info(catalog_id, &spec.path, model, &loaded);
                *lock(&self.sharplight.held) = Some(Held {
                    info: info.clone(),
                    spec: spec.clone(),
                });
                Some(info)
            }
            Err(reason) => {
                warn!(
                    "Sharplight didn't load the model '{model_id}' ({reason}); \
                     the transcription worker loads it"
                );
                None
            }
        }
    }

    /// Lets the helper go of its model now, or, while a load or run of it is
    /// under way, once that is done (`held`: it held the model when the
    /// unload was asked for).
    pub(super) fn let_helper_go(
        &self,
        recognition: &Arc<SharplightRecognition>,
        held: bool,
    ) -> Option<thread::JoinHandle<()>> {
        let turn = match self.sharplight.turn.try_lock() {
            Ok(turn) => Some(turn),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        let Some(_turn) = turn else {
            let recognition = Arc::clone(recognition);
            let side = Arc::clone(&self.sharplight);
            let asked_at = side.loads.load(Ordering::SeqCst);
            return Some(thread::spawn(move || {
                let _turn = lock(&side.turn);
                // A load asked for after this unload brought its own model;
                // one that was under way has its model let go.
                if side.loads.load(Ordering::SeqCst) == asked_at {
                    *lock(&side.held) = None;
                    recognition.engine().unload();
                }
            }));
        };
        // Nothing of the helper's is under way.
        if held {
            recognition.engine().unload();
        }
        None
    }
}

/// The family of the model in `file`, as the worker reports it for a loaded
/// one: the catalog's for a model of the catalog's, else what the file's
/// header names (the person's own file, another quantization); empty where
/// neither says.
fn family_of(catalog_id: Option<&str>, file: &Path) -> String {
    catalog_id
        .and_then(danywhere_core::catalog::architecture)
        .map(str::to_string)
        .or_else(|| GgufHeaderProber.probe_file(file).architecture)
        .unwrap_or_default()
}

/// What a model reads as while the helper holds it: what the models'
/// registry says of it (`model`), on what the helper loaded it (`loaded`).
///
/// As streaming only where the registry says the model streams and its own
/// stream runs in the helper too
/// (`danywhere_core::recognition::streams_in_helper`): the dictation's stream
/// then goes to the helper (`live.rs`); any other stream would go to the
/// worker, which holds nothing. As taking the word lists only where the
/// helper says it passes them on and the model is one that decodes with a
/// prompt ([`WHISPER`]); as translating only where the registry says the
/// model translates and the helper says so too. The registry and the helper
/// have to agree: a helper from before it said either gets neither, and one
/// that says too much gives a model nothing the app doesn't know of it.
pub(super) fn sharplight_info(
    catalog_id: Option<&str>,
    file: &Path,
    model: &ModelInfo,
    loaded: &Loaded,
) -> LoadedInfo {
    // Its family as the architecture ([`family_of`]), and the catalog's id
    // as the variant. The worker reads the variant from the file and may
    // name it otherwise (Parakeet Ultra: `tdt-0.6b-ultra`); only a log line
    // shows it.
    let arch = family_of(catalog_id, file);
    let supports_vocabulary = loaded.takes_vocabulary && arch == WHISPER;
    LoadedInfo {
        arch,
        variant: catalog_id.unwrap_or_default().to_string(),
        backend: format!("sharplight-{}", loaded.provider),
        device: loaded.device.clone(),
        on_gpu: loaded.provider != "cpu",
        capabilities: Capabilities {
            languages: model.supported_languages.clone(),
            supports_language_detect: model.supports_language_detection,
            supports_translate: model.supports_translation && loaded.translates,
            supports_streaming: model.supports_streaming
                && danywhere_core::recognition::streams_in_helper(catalog_id),
        },
        supports_initial_prompt: false,
        // Long audio is cut at pauses into pieces the helper takes whole.
        supports_long_form: false,
        supports_vocabulary,
    }
}
