pub mod audio;
pub mod chunking;
pub mod constants;
pub(crate) mod cpu_engine;
pub mod lang_id;
// DanyWhere: the text functions are a core module now (`transcript_text`).
pub use crate::transcript_text as text;
pub mod utils;
pub mod vad;

pub use audio::{
    decode_audio_file, list_output_devices, read_opus_samples, read_recording_samples,
    read_wav_samples, recording_file_name, save_opus_file, save_recording, save_wav_file,
    verify_recording, verify_wav_file, write_playback_wav, CaptureSink, CaptureVad, VadPolicy,
    RECORDING_EXTENSION,
};
pub use lang_id::detect_output_language;
pub use text::{
    apply_custom_words_with_replacements, apply_word_list_matches, normalize_transcription_output,
    remove_filler_words, word_list_candidates, OutputLanguageEvidence, WordListMatch,
};
pub use utils::get_cpal_host;
pub use vad::{EarshotVad, SileroVad, SpeechScorer, VoiceActivityDetector};
