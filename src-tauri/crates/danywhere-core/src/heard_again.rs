//! DanyWhere: an entry's recording heard again in the parts its text
//! pieces cut it into ("Transcribe Again", the redo for the profile of the
//! application in front): at the very samples its dictation cut it
//! (`history_entry::EntryTextPieces::places`, `piece_cuts::parts_at`),
//! each part by itself and padded where short (`piece_cuts::padded`), as
//! the dictation heard it. Where a part fails and nothing was cancelled,
//! the whole recording in one run, its pieces behind what was spoken, so
//! that nothing is lost. A recording without a piece inside it is one run
//! of all its samples, as before.

use crate::context_collection::SpokenPart;
use crate::history_entry::EntryTextPieces;
use crate::piece_cuts::{self, PiecePlace};
use crate::transcription_result::Transcription;

/// What a recording heard again gave.
pub struct HeardAgain {
    /// The parts' runs as one transcription (`Transcription::of_parts`), or
    /// the one run.
    pub transcription: Transcription,
    /// What was spoken, part by part; one part for a recording not cut.
    pub parts: Vec<SpokenPart>,
    /// Where each of the entry's pieces stands in the recording, in their
    /// order: where the dictation cut it, also after a failure, whose one
    /// part puts them behind what was spoken in its text.
    pub places: Vec<PiecePlace>,
}

/// Hears `samples`, the recording of an entry with the text `pieces`,
/// again with `transcribe` (`None`: cancelled, and nothing more is run).
/// `cancelled` says whether a failure came of a cancel, which runs nothing
/// more either.
pub fn hear(
    samples: Vec<f32>,
    pieces: &EntryTextPieces,
    transcribe: &mut dyn FnMut(Vec<f32>) -> anyhow::Result<Option<Transcription>>,
    cancelled: &dyn Fn() -> bool,
) -> anyhow::Result<Option<HeardAgain>> {
    let places = pieces.places(samples.len());
    let planned = piece_cuts::parts_at(samples.len(), pieces.spoken_from_ms, &places);
    let mut sent = None;
    if planned.len() > 1 {
        let mut runs: Vec<Transcription> = Vec::with_capacity(planned.len());
        let mut failed = None;
        for part in &planned {
            match transcribe(piece_cuts::padded(samples[part.samples.clone()].to_vec())) {
                Ok(Some(run)) => runs.push(run),
                Ok(None) => return Ok(None),
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            }
        }
        match failed {
            None => {
                let parts: Vec<SpokenPart> = planned
                    .iter()
                    .zip(&runs)
                    .map(|(part, run)| SpokenPart {
                        text: run.text.clone(),
                        from_ms: part.from_ms,
                    })
                    .collect();
                return Ok(Some(HeardAgain {
                    transcription: Transcription::of_parts(&parts, runs),
                    parts,
                    places,
                }));
            }
            Some(error) if cancelled() => return Err(error),
            Some(error) => {
                log::warn!(
                    "A part of the recording wasn't heard again ({error}); the whole \
                     recording is, its text pieces behind it"
                );
                // What a server got of the parts counts for the whole run.
                let (_, failed) = crate::sent_recording::RecordingSent::split(error);
                sent = runs
                    .iter_mut()
                    .map(|run| run.server.take())
                    .fold(failed, crate::sent_recording::either);
            }
        }
    }
    // After a failure the cuts stay, for the next time it is heard again;
    // what was spoken is one part that begins after them, so that the
    // pieces stand behind it in its text.
    let first_of = if planned.len() > 1 {
        behind(&places, samples.len())
    } else {
        places.clone()
    };
    let from_ms = piece_cuts::parts_at(samples.len(), pieces.spoken_from_ms, &first_of)
        .first()
        .map_or(pieces.spoken_from_ms, |part| part.from_ms);
    let Some(mut transcription) = transcribe(samples)? else {
        return Ok(None);
    };
    if sent.is_some() {
        transcription.server = crate::sent_recording::either(transcription.server.take(), sent);
    }
    Ok(Some(HeardAgain {
        parts: vec![SpokenPart {
            text: transcription.text.clone(),
            from_ms,
        }],
        transcription,
        places,
    }))
}

/// `places` with every piece that stood inside a recording of `len`
/// samples moved behind it; those before what was spoken stay. For the
/// moment what was spoken counts as begun where it is one part.
pub fn behind(places: &[PiecePlace], len: usize) -> Vec<PiecePlace> {
    places
        .iter()
        .map(|piece| PiecePlace {
            place: piece.place.map(|place| if place == 0 { 0 } else { len }),
            ..*piece
        })
        .collect()
}

#[cfg(test)]
mod tests;
