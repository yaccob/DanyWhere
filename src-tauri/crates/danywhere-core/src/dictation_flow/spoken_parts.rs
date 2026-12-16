//! DanyWhere: what was spoken in a dictation, in the parts the text pieces
//! collected while its recording ran cut it into (`recording_cuts`), so
//! that each piece stands where the person was speaking at its press.
//!
//! A dictation without such a piece is transcribed as before: one run of
//! the whole recording, the live decode's result where it has one.

use crate::context_collection::{SpokenPart, TextPieces};
use crate::recording_cuts::{self, PiecePlace, PlannedPart, Timeline};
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

/// The parts of `samples`, a recording begun at `began_ms`, for `pieces`.
pub(super) fn plan(
    pieces: &TextPieces,
    began_ms: i64,
    samples: &[f32],
    timeline: &Timeline,
) -> Planned {
    let places = places_of(pieces, began_ms, samples.len(), timeline);
    Planned {
        parts: recording_cuts::plan(samples, began_ms, &places),
        places,
    }
}

/// Transcribes `samples` as `planned` cuts them: one part as before
/// (`Transcribe::transcribe`, the live decode's result where it has one);
/// several each by itself (`Transcribe::transcribe_parts`), a part with
/// nothing to hear in it (`recording_cuts::heard_in`) not at all.
pub(super) fn transcribe<P: Transcribe + ?Sized>(
    ports: &P,
    samples: Vec<f32>,
    planned: &Planned,
    began_ms: i64,
    settings: &AppSettings,
    load_end_model: bool,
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
    let audible: Vec<bool> = planned
        .parts
        .iter()
        .map(|part| recording_cuts::heard_in(&samples, part.samples.clone()))
        .collect();
    let runs: Vec<Vec<f32>> = planned
        .parts
        .iter()
        .zip(&audible)
        .filter(|(_, heard)| **heard)
        .map(|(part, _)| samples[part.samples.clone()].to_vec())
        .collect();
    log::info!(
        "The recording is cut in {} parts for its text pieces; {} to transcribe",
        planned.parts.len(),
        runs.len()
    );
    let heard = match ports.transcribe_parts(runs, settings, load_end_model) {
        Ok(heard) => heard,
        Err(error) => {
            let spoken = Spoken::whole("", planned.first_from(began_ms), planned.places.clone());
            return (Err(error), spoken);
        }
    };
    let mut heard = heard.into_iter();
    let mut runs_heard = Vec::new();
    let parts = planned
        .parts
        .iter()
        .zip(&audible)
        .map(|(part, audible)| {
            let text = if *audible {
                match heard.next() {
                    Some(run) => {
                        let text = run.text.clone();
                        runs_heard.push(run);
                        text
                    }
                    None => String::new(),
                }
            } else {
                String::new()
            };
            SpokenPart {
                text,
                from_ms: part.from_ms,
            }
        })
        .collect::<Vec<_>>();
    let transcription = Transcription::of_parts(&parts, runs_heard);
    (
        Ok(transcription),
        Spoken {
            parts,
            places: planned.places.clone(),
        },
    )
}

#[cfg(test)]
mod tests;
