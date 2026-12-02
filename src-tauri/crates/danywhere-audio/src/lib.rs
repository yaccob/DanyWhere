//! DanyWhere's audio adapter: the microphone and its recorder, voice
//! detection, decoding of audio files, the feedback sounds with the user's
//! sound file, and the clamshell check that picks the microphone.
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
//! The fakes (`audio_toolkit::audio::fake_output`, the output devices;
//! `recorder::fake_microphone`, a recorder over handy-recorder's fake
//! microphone) are compiled with `cfg(any(test, feature = "test-support"))`;
//! other crates' tests turn the feature on through their dev-dependency.
//!
//! The bundled sounds and the Silero model stay in the app's resources
//! (`src-tauri/resources`); the code finds them through `AppPaths`, the
//! tests through `../../resources`.

pub mod audio_feedback;
pub mod audio_toolkit;
pub mod helpers;
pub mod recorder;
pub mod sound_file;
