pub mod audio;
pub mod chunking;
pub mod constants;
pub mod cpu_engine;
pub mod lang_id;
// DanyWhere: the text functions are a core module now (`transcript_text`).
use danywhere_core::transcript_text as text;
pub mod utils;
pub mod vad;

// The History's recording files (Ogg Opus and old WAV: `save_recording`,
// `read_wav_samples`, …) are not here: they belong to the storage adapter.
pub use audio::{decode_audio_file, list_output_devices, CaptureSink, CaptureVad};
pub use lang_id::detect_output_language;
pub use text::{
    apply_custom_words_with_replacements, apply_word_list_matches, normalize_transcription_output,
    remove_filler_words, word_list_candidates, OutputLanguageEvidence, WordListMatch,
};
pub use utils::get_cpal_host;
pub use vad::{EarshotVad, SegmentThresholds, SileroVad, SpeechScorer, VoiceActivityDetector};
