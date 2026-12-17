//! DanyWhere: what was spoken in a dictation, in the parts the text pieces
//! collected while its recording ran cut it into (`piece_cuts`), so
//! that each piece stands where the person was speaking at its press.
//!
//! A dictation without such a piece is transcribed as before: one run of
//! the whole recording, the live decode's result where it has one.

use crate::context_collection::{SpokenPart, TextPieces};
use crate::piece_cuts::{self, PiecePlace, PlannedPart, Timeline};
use crate::settings::AppSettings;
use crate::transcription_result::Transcription;

use super::ports::Transcribe;

/// What was spoken, in the parts of its recording.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Spoken {
    /// Each part's text and the moment it counts as begun
    /// (`context_collection::dictation_parts`); one for a recording that
    /// wasn't cut.
    pub(super) parts: Vec<SpokenPart>,
    /// Where each of the dictation's text pieces lies in its recording, in
    /// the order of its text pieces, for History.
    pub(super) places: Vec<PiecePlace>,
    /// Whether what came before a spoken instruction's key was a pause and
    /// wasn't transcribed (`HeardBefore::Pause`): a redo for another
    /// profile doesn't transcribe it again by itself
    /// (`profile_redo::MadeWith::pause`).
    pub(super) pause: bool,
}

impl Spoken {
    /// What was spoken as one part, `text`, from `from_ms`.
    pub(super) fn whole(text: &str, from_ms: i64, places: Vec<PiecePlace>) -> Self {
        Self {
            parts: vec![SpokenPart {
                text: text.to_string(),
                from_ms,
            }],
            places,
            pause: false,
        }
    }

    /// Whether the recording was cut.
    #[cfg(test)]
    pub(super) fn is_cut(&self) -> bool {
        self.parts.len() > 1
    }

    /// The one part's text after the word lists' check changed the
    /// transcript to `text`; with several parts, `apply` changes each.
    pub(super) fn checked(&mut self, text: &str, apply: impl Fn(&str) -> String) {
        if let [part] = self.parts.as_mut_slice() {
            part.text = text.to_string();
        } else {
            for part in &mut self.parts {
                part.text = apply(&part.text);
            }
        }
    }
}

/// The parts a dictation's recording is cut into for its text pieces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Planned {
    pub(super) parts: Vec<PlannedPart>,
    pub(super) places: Vec<PiecePlace>,
}

impl Planned {
    /// Whether the recording is cut.
    pub(super) fn cuts(&self) -> bool {
        self.parts.len() > 1
    }

    /// The first part's moment, for what was spoken as one part.
    pub(super) fn first_from(&self, began_ms: i64) -> i64 {
        self.parts.first().map_or(began_ms, |part| part.from_ms)
    }
}

/// Where each of `pieces` lies in a recording of `samples` begun at
/// `began_ms`, by its `timeline`: before it for a piece collected before,
/// else at the samples kept by its press. Without a timeline (a recording
/// nothing noted), behind what was spoken.
pub(super) fn places_of(
    pieces: &TextPieces,
    began_ms: i64,
    samples: usize,
    timeline: &Timeline,
) -> Vec<PiecePlace> {
    pieces
        .pieces()
        .iter()
        .map(|piece| PiecePlace {
            taken_at_ms: piece.taken_at_ms,
            place: if piece.taken_at_ms < began_ms {
                None
            } else if timeline.is_empty() {
                Some(samples)
            } else {
                Some(timeline.place_at(piece.taken_at_ms))
            },
        })
        .collect()
}

/// The parts of `samples`, a recording begun at `began_ms`, for `pieces`,
/// each piece at the cut it stands at (`piece_cuts::plan`).
pub(super) fn plan(
    pieces: &TextPieces,
    began_ms: i64,
    samples: &[f32],
    timeline: &Timeline,
) -> Planned {
    let presses = places_of(pieces, began_ms, samples.len(), timeline);
    let piece_cuts::Plan { parts, places } =
        piece_cuts::plan(samples, began_ms, &presses, timeline);
    Planned { parts, places }
}

/// Transcribes `samples` as `planned` cuts them: one part as before
/// (`Transcribe::transcribe`, the live decode's result where it has one);
/// several each by itself, padded where short (`piece_cuts::padded`), on
/// the model kept loaded (`Transcribe::transcribe_parts`). Where they fail
/// and the dictation wasn't cancelled (`cancelled`), the whole recording in
/// one run, and its pieces behind what was spoken, so that nothing is lost.
/// `release`: the model unloads afterwards if it unloads right after use
/// (`Transcribe::release_model`); a dictation with a spoken instruction
/// still needs it.
pub(super) fn transcribe<P: Transcribe + ?Sized>(
    ports: &P,
    samples: Vec<f32>,
    planned: &Planned,
    began_ms: i64,
    settings: &AppSettings,
    (load_end_model, release): (bool, bool),
    cancelled: &dyn Fn() -> bool,
) -> (anyhow::Result<Transcription>, Spoken) {
    if !planned.cuts() {
        let transcribed = ports.transcribe(samples, settings, load_end_model);
        let text = transcribed
            .as_ref()
            .map(|heard| heard.text.clone())
            .unwrap_or_default();
        let spoken = Spoken::whole(&text, planned.first_from(began_ms), planned.places.clone());
        return (transcribed, spoken);
    }
    let runs: Vec<Vec<f32>> = planned
        .parts
        .iter()
        .map(|part| piece_cuts::padded(samples[part.samples.clone()].to_vec()))
        .collect();
    log::info!(
        "The recording is cut in {} parts for its text pieces",
        planned.parts.len()
    );
    let heard = ports
        .transcribe_parts(runs, settings, load_end_model)
        .and_then(|heard| {
            if heard.len() == planned.parts.len() {
                Ok(heard)
            } else {
                Err(anyhow::anyhow!(
                    "{} parts transcribed of {}",
                    heard.len(),
                    planned.parts.len()
                ))
            }
        });
    let done = match heard {
        Ok(heard) => {
            let parts: Vec<SpokenPart> = planned
                .parts
                .iter()
                .zip(&heard)
                .map(|(part, run)| SpokenPart {
                    text: run.text.clone(),
                    from_ms: part.from_ms,
                })
                .collect();
            (
                Ok(Transcription::of_parts(&parts, heard)),
                Spoken {
                    parts,
                    places: planned.places.clone(),
                    pause: false,
                },
            )
        }
        Err(error) if cancelled() => (
            Err(error),
            Spoken::whole("", planned.first_from(began_ms), planned.places.clone()),
        ),
        Err(error) => {
            log::warn!(
                "The parts of the recording weren't transcribed ({error}); the whole \
                 recording is, its text pieces behind it"
            );
            let (_, sent) = crate::sent_recording::RecordingSent::split(error);
            // The cuts stay for "Transcribe Again"; what was spoken is one
            // part that begins after them, so the pieces stand behind it.
            let behind = crate::heard_again::behind(&planned.places, samples.len());
            let first_from = piece_cuts::parts_at(samples.len(), began_ms, &behind)
                .first()
                .map_or(began_ms, |part| part.from_ms);
            let whole = ports
                .transcribe_instruction(samples, settings, true)
                .map(|mut heard| {
                    if sent.is_some() {
                        heard.server = crate::sent_recording::either(heard.server.take(), sent);
                    }
                    heard
                });
            let text = whole
                .as_ref()
                .map(|heard| heard.text.clone())
                .unwrap_or_default();
            (
                whole,
                Spoken::whole(&text, first_from, planned.places.clone()),
            )
        }
    };
    if release {
        ports.release_model();
    }
    done
}

#[cfg(test)]
mod tests;
