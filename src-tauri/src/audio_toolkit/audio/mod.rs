// Re-export all audio components
mod decode;
mod device;
#[cfg(test)]
pub(crate) mod fake_output;
mod sink;
mod visualizer;

pub use decode::decode_audio_file;
pub use device::{
    list_microphones, list_output_devices, output_device_name, MicrophoneDevice, OutputDeviceInfo,
    OutputHost, SystemOutputHost,
};
pub use sink::{
    AudioFrameCallback, CaptureSink, CaptureVad, CapturedAudio, LevelCallback, RecordingSections,
    SplitSection, VadPolicy,
};
// The History's recording files live in danywhere-storage (strand A1).
pub use danywhere_storage::recording::{
    read_opus_samples, read_recording_samples, read_wav_samples, recording_file_name,
    save_opus_file, save_recording, save_wav_file, verify_recording, verify_wav_file,
    write_playback_wav, RECORDING_EXTENSION,
};
pub use visualizer::AudioVisualiser;
