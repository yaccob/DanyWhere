//! What the worker needs of a speech engine: the port between its logic
//! (`serve`) and Sharplight (`sharplight_engine`). The logic never names
//! Sharplight, so its tests run without the library and without a model.

use std::path::Path;

/// What a device computes on, as far as the choice of a device cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    DiscreteGpu,
    IntegratedGpu,
    VirtualGpu,
    Other,
    /// The CPU provider's own device, or a software renderer a GPU provider
    /// lists (llvmpipe).
    Cpu,
}

/// One device of a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// What a load names it by, such as `metal:0`.
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
}

impl Device {
    /// The device as the `loaded` event tells it.
    pub fn describe(&self) -> String {
        format!("{} ({})", self.name, self.id)
    }
}

/// A whole recording's text, and the language the model found, when it
/// reports one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
    pub language: Option<String>,
}

/// Text of a stream.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    /// Confirmed text, to append; or the whole text after the last confirmed
    /// one, which may still change.
    pub confirmed: bool,
    pub text: String,
    /// Where the text ends in the stream's audio, in seconds.
    pub end_s: f64,
    /// The audio received when the update was made, in seconds.
    pub received_s: f64,
}

/// Where a stream's updates go. Called on a thread of the engine, one call
/// at a time and in order.
pub type UpdateSink = Box<dyn FnMut(Update) + Send + 'static>;

/// A speech engine: its devices, and models loaded on them.
pub trait Engine {
    /// The engine's build, as `hello` tells it.
    fn version(&self) -> String;

    /// The devices of `provider` (`metal`, `vulkan`, `cpu`), in the order
    /// the engine lists them; `Err` when the engine has no such provider.
    fn devices(&self, provider: &str) -> Result<Vec<Device>, String>;

    /// Loads the model in the file `model` on `device`.
    fn load(&self, model: &Path, device: &Device) -> Result<Box<dyn Model>, String>;
}

/// A loaded speech model. Dropping it lets it go.
pub trait Model {
    /// What kind of model it is, for the `loaded` event.
    fn recognizer(&self) -> String;

    /// The language a warm-up names: `Some` only for a model that can't run
    /// without one.
    fn warm_up_language(&self) -> Option<String>;

    /// Transcribes a whole recording (16 kHz mono); without a language the
    /// model's default (it detects, where it can).
    fn transcribe(&self, samples: &[f32], language: Option<&str>) -> Result<Transcript, String>;

    /// Begins a stream whose updates go to `sink`. `update_ms` is how much
    /// new audio makes the engine look for the next update.
    fn begin(
        &self,
        language: Option<&str>,
        update_ms: u32,
        sink: UpdateSink,
    ) -> Result<Box<dyn Stream>, String>;
}

/// A stream in progress.
pub trait Stream {
    /// Audio of the stream (16 kHz mono). Returns at once.
    fn push(&mut self, samples: &[f32]) -> Result<(), String>;

    /// Ends the audio and waits until the rest is decoded and told.
    fn finish(self: Box<Self>) -> Result<(), String>;

    /// Drops the stream without confirming the rest; no update follows.
    fn cancel(self: Box<Self>);
}
