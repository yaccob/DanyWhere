//! DanyWhere: where a dictation's recording is cut for the text pieces
//! collected while it ran, so that each piece stands where the person was
//! speaking when they pressed its key.
//!
//! The recording a dictation keeps is speech only: the sink leaves out what
//! its voice activity detection didn't keep (`danywhere-audio`'s
//! `CaptureSink`). So a piece's place in it is not the time of its press
//! minus the recording's start, but the number of samples kept up to the
//! press, which the sink notes as it keeps them ([`Timeline`]).
//!
//! The cut itself is the instruction key's cut, a cut between two samples,
//! so that every sample lands in exactly one part and nothing is heard
//! twice or lost; it lies not at the press itself but in the quietest
//! stretch of [`QUIET_MS`] within [`SEARCH_MS`] on either side of it
//! ([`quiet_cut`]), so that a word spoken across the press stays whole
//! wherever the speaker took a breath nearby. [`plan`] gives the parts of a
//! recording and the moment each begins, for
//! `context_collection::dictation_parts`; History keeps each piece's place
//! (`history_entry::EntryTextPiece::recording_place`), so that "Transcribe
//! Again" cuts at the very same samples.

use std::ops::Range;

/// Samples per second of a recording.
pub const SAMPLE_RATE: usize = 16_000;

/// How far on either side of a press the cut looks for a pause, in
/// milliseconds.
pub const SEARCH_MS: usize = 1_500;

/// The stretch whose loudness the cut compares, in milliseconds: a pause
/// between two words, shortened as the sink shortens it, is longer.
pub const QUIET_MS: usize = 100;

/// The step from one stretch to the next, in milliseconds.
const STEP_MS: usize = 10;

const fn samples_of(ms: usize) -> usize {
    ms * SAMPLE_RATE / 1_000
}

/// When the sink kept how many samples of a recording: after each frame it
/// was handed, the moment (milliseconds since the Unix epoch) and the number
/// of samples kept so far. Frames come every 32 ms or so.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    marks: Vec<(i64, usize)>,
}

impl Timeline {
    /// Notes that `kept` samples were kept by `at_ms`.
    pub fn note(&mut self, at_ms: i64, kept: usize) {
        self.marks.push((at_ms, kept));
    }

    /// The number of samples kept by `at_ms`: the place in the recording of
    /// a press at that moment.
    pub fn place_at(&self, at_ms: i64) -> usize {
        self.marks
            .iter()
            .take_while(|(at, _)| *at <= at_ms)
            .last()
            .map_or(0, |(_, kept)| *kept)
    }

    /// Whether nothing was noted (a recording that came from elsewhere).
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }
}

/// A text piece as the cut sees it: when its key was pressed and its place
/// in the recording, `None` for one collected before the recording began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PiecePlace {
    pub taken_at_ms: i64,
    pub place: Option<usize>,
}

/// One part of a recording: its samples and the moment it counts as begun
/// for the order of pieces and spoken parts
/// (`context_collection::SpokenPart::from_ms`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedPart {
    pub samples: Range<usize>,
    pub from_ms: i64,
}

/// The parts of `samples`, a recording begun at `began_ms`, for `pieces`
/// collected for its dictation (in any order). A piece whose place lies
/// inside what was heard cuts the recording at a pause near it
/// ([`quiet_cut`]), and the part after it begins at its press; one placed
/// before anything was kept goes before what was spoken, one placed at or
/// after the last sound behind it, and neither cuts. Without a piece that
/// cuts, one part: the whole recording. The parts cover every sample
/// exactly once, in order.
pub fn plan(samples: &[f32], began_ms: i64, pieces: &[PiecePlace]) -> Vec<PlannedPart> {
    // Up to the last sound: a short recording is padded with zeros behind.
    let heard = samples
        .iter()
        .rposition(|sample| *sample != 0.0)
        .map_or(0, |last| last + 1);
    let first_from = pieces
        .iter()
        .filter(|piece| piece.place == Some(0))
        .map(|piece| piece.taken_at_ms)
        .fold(began_ms, i64::max);
    let mut cutting: Vec<&PiecePlace> = pieces
        .iter()
        .filter(|piece| piece.place.is_some_and(|place| place > 0 && place < heard))
        .collect();
    cutting.sort_by_key(|piece| piece.taken_at_ms);

    let mut parts = Vec::with_capacity(cutting.len() + 1);
    let mut start = 0;
    let mut from_ms = first_from;
    for piece in cutting {
        let place = piece.place.unwrap_or(start);
        let cut = quiet_cut(samples, place, start..heard).max(start);
        parts.push(PlannedPart {
            samples: start..cut,
            from_ms,
        });
        start = cut;
        from_ms = piece.taken_at_ms.max(from_ms);
    }
    parts.push(PlannedPart {
        samples: start..samples.len(),
        from_ms,
    });
    parts
}

/// Where to cut `samples` for a press at `place`, within `allowed`: the
/// middle of the quietest stretch of [`QUIET_MS`] within [`SEARCH_MS`] on
/// either side of the press, its loudness weighed by its distance (up to
/// twice at the edge of the reach), so that of two pauses the nearer one
/// wins;
/// where the recording is too short around it for a stretch, the press
/// itself.
pub fn quiet_cut(samples: &[f32], place: usize, allowed: Range<usize>) -> usize {
    let allowed = allowed.start..allowed.end.min(samples.len());
    let place = place.clamp(allowed.start, allowed.end.max(allowed.start));
    let window = samples_of(QUIET_MS);
    let from = place
        .saturating_sub(samples_of(SEARCH_MS))
        .max(allowed.start);
    let to = (place + samples_of(SEARCH_MS)).min(allowed.end);
    if to < from + window {
        return place;
    }
    // Sums of squares, so that each stretch costs two lookups.
    let mut sums = Vec::with_capacity(to - from + 1);
    sums.push(0.0f64);
    for sample in &samples[from..to] {
        let last = *sums.last().unwrap_or(&0.0);
        sums.push(last + f64::from(*sample) * f64::from(*sample));
    }
    let step = samples_of(STEP_MS).max(1);
    let reach = samples_of(SEARCH_MS) as f64;
    let mut best: Option<(f64, usize, usize)> = None;
    let mut offset = 0;
    while offset + window <= to - from {
        let middle = from + offset + window / 2;
        let distance = middle.abs_diff(place);
        // A stretch twice as far counts as a little louder: of two pauses
        // the nearer one, while speech never beats a pause.
        let score = (sums[offset + window] - sums[offset]) * (1.0 + distance as f64 / reach);
        let better = best.is_none_or(|(quietest, _, nearest)| {
            score < quietest || (score == quietest && distance < nearest)
        });
        if better {
            best = Some((score, middle, distance));
        }
        offset += step;
    }
    best.map_or(place, |(_, middle, _)| middle)
}

/// Whether `part` of `samples` holds anything to transcribe: its loudest
/// stretch of [`QUIET_MS`] reaches a hundredth of the energy (−20 dB) of
/// the recording's loudest. The rest of a pause between two pieces pressed
/// one after the other doesn't, and isn't run: a model would make a word up
/// from it.
pub fn heard_in(samples: &[f32], part: Range<usize>) -> bool {
    let loudest = |range: Range<usize>| {
        let window = samples_of(QUIET_MS);
        samples[range]
            .chunks(window)
            .map(|chunk| {
                chunk
                    .iter()
                    .map(|sample| f64::from(*sample) * f64::from(*sample))
                    .sum::<f64>()
                    / window as f64
            })
            .fold(0.0, f64::max)
    };
    let part = part.start.min(samples.len())..part.end.min(samples.len());
    let here = loudest(part);
    here > 0.0 && here >= loudest(0..samples.len()) / 100.0
}

#[cfg(test)]
mod tests;
