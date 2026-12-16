// Re-export all audio components
pub mod arrival_gaps;
mod decode;
mod device;
#[cfg(any(test, feature = "test-support"))]
pub mod fake_output;
mod sink;
pub mod transport;
mod visualizer;

pub use decode::decode_audio_file;
pub use device::{
    list_microphones, list_output_devices, output_device_name, MicrophoneDevice, OutputDeviceInfo,
    OutputHost, SystemOutputHost,
};
pub use sink::{
    AudioFrameCallback, CaptureSink, CaptureVad, CapturedAudio, LevelCallback, RecordingSections,
    SplitSection,
};
pub use visualizer::AudioVisualiser;
