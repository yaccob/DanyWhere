//! DanyWhere's audio adapter: the microphone, voice detection, decoding of
//! audio files, the output devices of the feedback sounds and the clamshell
//! check that picks the microphone.
//!
//! An adapter of the backend's three layers: it depends on the core
//! (`danywhere-core`) and on audio libraries, never on Tauri or another
//! adapter. The transcription reads what it records; the recorder hands its
//! frames to the core's port `audio_stream::LiveFrames`, so it knows nothing
//! of the transcription.
//!
//! The app crate re-exports each module at its old path (`crate::<module>`),
//! so code that has not moved yet keeps its paths.
//!
//! The fake output devices (`audio_toolkit::audio::fake_output`) are
//! compiled with `cfg(any(test, feature = "test-support"))`; other crates'
//! tests turn the feature on through their dev-dependency.

pub mod audio_toolkit;
pub mod helpers;
