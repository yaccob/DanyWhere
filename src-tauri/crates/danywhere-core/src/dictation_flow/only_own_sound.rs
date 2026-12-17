//! DanyWhere: an ordinary dictation, without an instruction's key, in which
//! nothing but the app's own start sound was heard. It is a pause, as a
//! dictation in which nothing was heard: Whisper would make words up from
//! the sound, and they would go in.

use std::time::Instant;

use super::ports::{only_own_sound_in_dictation, Recording, Transcribe};
use super::spoken_parts::{Planned, Spoken};
use crate::settings::AppSettings;
use crate::transcription_result::Transcription;

/// Whether nothing but the app's own start sound was heard in `recording`
/// ([`only_own_sound_in_dictation`]): asked only where the detector heard
/// little enough voice for the sound to explain it.
pub(super) fn heard<P: Transcribe + ?Sized>(
    ports: &P,
    recording: &Recording,
    settings: &AppSettings,
) -> bool {
    let look_began = Instant::now();
    let only_own_sound =
        !recording.samples.is_empty() && only_own_sound_in_dictation(ports, recording, settings);
    if only_own_sound {
        log::info!(
            "Only the app's own start sound was heard in the dictation (looked at in {:?}); \
             nothing of it is transcribed",
            look_began.elapsed()
        );
    }
    only_own_sound
}

/// What such a dictation gives instead of a transcription: no text, in no
/// model's run. What went ahead to a server or the model here while it ran
/// is dropped; what a server got of it meanwhile stays said in History.
pub(super) fn pause<P: Transcribe + ?Sized>(
    ports: &P,
    planned: &Planned,
    recording_began_ms: i64,
) -> (anyhow::Result<Transcription>, Spoken) {
    let server = ports.drop_live();
    ports.release_model();
    let mut spoken = Spoken::whole(
        "",
        planned.first_from(recording_began_ms),
        planned.places.clone(),
    );
    spoken.pause = true;
    (
        Ok(Transcription {
            server,
            ..Transcription::nothing()
        }),
        spoken,
    )
}
