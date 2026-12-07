//! Sharplight as the worker's engine (`crate::engine`): its C API through
//! Sharplight's Rust bindings, which load the native library at run time.
//! The only module that names Sharplight.

use std::path::{Path, PathBuf};

use crate::engine::{Device, DeviceKind, Engine, Model, Stream, Transcript, Update, UpdateSink};
use crate::pin;
use crate::protocol::SAMPLE_RATE;

/// Sharplight with this system's GPU provider and the CPU.
pub struct SharplightEngine {
    engine: sharplight::Engine,
    version: String,
    providers: Vec<String>,
}

impl SharplightEngine {
    /// Opens Sharplight. `library` names the native library's file or its
    /// folder; without it the bindings look in `SHARPLIGHT_LIBRARY`, beside
    /// the worker and on the system's search path. The library must be the
    /// one this worker was built for: with the ABI and every function the
    /// bindings know (which the bindings check as they load it), and from
    /// `commit`, which its version or the file `SOURCE` beside it says
    /// ([`pin::pair`]). `storage` is where the engine keeps what it
    /// compiles; without it Sharplight's own folder in the user's cache.
    pub fn open(
        library: Option<&Path>,
        storage: Option<PathBuf>,
        gpu_provider: &str,
        commit: &str,
    ) -> Result<Self, String> {
        if let Some(library) = library {
            sharplight::load_library(library).map_err(|error| error.to_string())?;
        }
        let version = sharplight::version().map_err(|error| error.to_string())?;
        let source = sharplight::sys::loaded_path().and_then(source_beside);
        pin::pair(&version, source.as_deref(), commit)?;
        // A library built here names no commit (Sharplight's versioning
        // needs its git history): the pin is told with it then.
        let version = match pin::version_commit(&version) {
            Some(_) => version,
            None => format!("{version}+{}", &commit[..commit.len().min(10)]),
        };
        let providers = vec![gpu_provider.to_string(), "cpu".to_string()];
        // Warnings and errors only: the engine's own lines go to the
        // standard error, which the app writes into its log.
        let mut options = sharplight::EngineOptions::new()
            .providers(providers.clone())
            .log_level(sharplight::LogLevel::Warning);
        if let Some(storage) = storage {
            options = options.storage_root(storage);
        }
        let engine =
            sharplight::Engine::with_options(options).map_err(|error| error.to_string())?;
        Ok(Self {
            engine,
            version,
            providers,
        })
    }
}

/// The text of the file `SOURCE` that `scripts/ci/sharplight-native.sh`
/// writes for the library at `library`: in the library's folder (as a
/// package holds it) or in the folder above (as the script lays it out).
fn source_beside(library: &Path) -> Option<String> {
    let folder = library.parent()?;
    [Some(folder), folder.parent()]
        .into_iter()
        .flatten()
        .find_map(|folder| std::fs::read_to_string(folder.join("SOURCE")).ok())
}

fn kind(kind: sharplight::DeviceKind) -> DeviceKind {
    match kind {
        sharplight::DeviceKind::DiscreteGpu => DeviceKind::DiscreteGpu,
        sharplight::DeviceKind::IntegratedGpu => DeviceKind::IntegratedGpu,
        sharplight::DeviceKind::VirtualGpu => DeviceKind::VirtualGpu,
        sharplight::DeviceKind::Cpu => DeviceKind::Cpu,
        sharplight::DeviceKind::Other => DeviceKind::Other,
    }
}

impl Engine for SharplightEngine {
    fn version(&self) -> String {
        self.version.clone()
    }

    fn devices(&self, provider: &str) -> Result<Vec<Device>, String> {
        if !self.providers.iter().any(|name| name == provider) {
            return Err("not available".to_string());
        }
        let devices = self.engine.devices().map_err(|error| error.to_string())?;
        Ok(devices
            .into_iter()
            .filter(|device| device.provider == provider)
            .map(|device| Device {
                id: device.id,
                name: device.name,
                kind: kind(device.kind),
            })
            .collect())
    }

    fn load(&self, model: &Path, device: &Device) -> Result<Box<dyn Model>, String> {
        let options = sharplight::ModelOptions::new(model)
            .task("speech-recognition")
            .device(device.id.as_str());
        let model = self
            .engine
            .load_model(&options)
            .map_err(|error| error.to_string())?;
        let info = model.task_info().map_err(|error| error.to_string())?;
        Ok(Box::new(SharplightModel { model, info }))
    }
}

/// A speech model Sharplight holds; dropping it unloads it.
struct SharplightModel {
    model: sharplight::Model,
    info: sharplight::TaskInfo,
}

impl Model for SharplightModel {
    fn recognizer(&self) -> String {
        [&self.info.architecture, &self.info.model_name]
            .into_iter()
            .find(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| "speech-recognition".to_string())
    }

    fn warm_up_language(&self) -> Option<String> {
        if self.info.requires_language {
            self.info.languages.first().cloned()
        } else {
            None
        }
    }

    fn transcribe(&self, samples: &[f32], language: Option<&str>) -> Result<Transcript, String> {
        let options = sharplight::TranscriptionOptions {
            language: language.map(str::to_string),
            ..Default::default()
        };
        let result = self
            .model
            .transcribe(samples, SAMPLE_RATE, 1, &options)
            .map_err(|error| error.to_string())?;
        Ok(Transcript {
            text: result.text,
            language: result.language,
        })
    }

    fn begin(
        &self,
        language: Option<&str>,
        update_ms: u32,
        mut sink: UpdateSink,
    ) -> Result<Box<dyn Stream>, String> {
        let options = sharplight::LiveTranscriptionOptions {
            language: language.map(str::to_string),
            update_interval_ms: update_ms,
            ..Default::default()
        };
        let live = self
            .model
            .transcribe_live_with(&options, move |update: sharplight::TranscriptUpdate| {
                let confirmed = update.is_final();
                sink(Update {
                    confirmed,
                    text: update.text,
                    end_s: update.end_ms / 1000.0,
                    received_s: update.received_ms / 1000.0,
                });
            })
            .map_err(|error| error.to_string())?;
        Ok(Box::new(SharplightStream { live }))
    }
}

/// A live transcription in progress.
struct SharplightStream {
    live: sharplight::LiveTranscription,
}

impl Stream for SharplightStream {
    fn push(&mut self, samples: &[f32]) -> Result<(), String> {
        self.live
            .push(samples, SAMPLE_RATE, 1)
            .map_err(|error| error.to_string())
    }

    fn finish(mut self: Box<Self>) -> Result<(), String> {
        self.live
            .finish()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn cancel(mut self: Box<Self>) {
        self.live.cancel();
        // Waits until the engine has let the stream go; that it was
        // cancelled is no news.
        let _ = self.live.finish();
    }
}
