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
//! twice or lost; it lies not at the press itself but in the pause nearest
//! to it within [`SEARCH_MS`] on either side ([`quiet_cut`]), so that a
//! word spoken across the press stays whole wherever the speaker took a
//! breath nearby. Where no voice was heard between a press and the cut
//! before it, before it or after it (the sink notes which samples its voice
//! activity detection heard a voice in, [`Timeline::voice_in`]), the piece
//! shares that cut, goes first or goes behind ([`settle`]), so that every
//! part holds a voice and none is left out. [`plan`] gives the parts of a
//! recording and the moment each begins, for
//! `context_collection::dictation_parts`; History keeps each piece's cut
//! (`history_entry::EntryTextPiece::recording_place`), so that "Transcribe
//! Again" cuts at the very same samples ([`parts_at`]).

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

/// The length a part shorter than a second is padded to with silence
/// before it is transcribed ([`padded`]), as a short recording is
/// (`danywhere-audio`'s recorder): a model gives a short clip without it
/// nothing, or a word it made up.
pub const PADDED_SAMPLES: usize = SAMPLE_RATE * 5 / 4;

/// Below this many samples a part is padded ([`padded`]).
pub const SHORT_PART_SAMPLES: usize = SAMPLE_RATE;

/// How loud, as the root of a stretch's mean square, a stretch of
/// [`FALLBACK_FRAME`] samples has to be to count as voice in a recording
/// whose voice nobody noted ([`Timeline::voice_in`]): −40 dBFS, under
/// quiet speech and over the soft rest of a pause the sink kept.
pub const FALLBACK_LEVEL: f32 = 0.01;

/// The stretch [`FALLBACK_LEVEL`] is measured over: one frame of the
/// voice activity detector.
pub const FALLBACK_FRAME: usize = 512;

/// A stretch counts as quiet as a pause where its energy is this share of
/// the loudest stretch within reach of the press, or less (−30 dB): of
/// such stretches the nearest to the press is the cut ([`quiet_cut`]).
const QUIET_SHARE: f64 = 0.001;

/// When the sink kept how many samples of a recording: after each frame it
/// was handed, the moment (milliseconds since the Unix epoch) and the number
/// of samples kept so far; and which of the samples it kept its voice
/// activity detection heard a voice in. Frames come every 32 ms or so.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    marks: Vec<(i64, usize)>,
    /// The samples kept in frames the detector heard a voice in, in order,
    /// neighbours joined; `None`: nobody noted it (a recording from
    /// elsewhere), and [`voice_in`](Self::voice_in) listens itself.
    voiced: Option<Vec<Range<usize>>>,
    /// Whether the voice it notes was judged by the samples' level alone,
    /// as in a recording without voice activity detection
    /// ([`Timeline::note_kept_by_level`]).
    by_level: bool,
}

impl Timeline {
    /// Notes that `kept` samples were kept by `at_ms`.
    pub fn note(&mut self, at_ms: i64, kept: usize) {
        self.marks.push((at_ms, kept));
    }

    /// Notes that the samples `kept` were kept from one frame, and whether
    /// the detector heard a voice in that frame (without a detector: any
    /// sound). Called for every frame, also one of which nothing was kept,
    /// so that a recording without voice says so.
    pub fn note_kept(&mut self, kept: Range<usize>, voiced: bool) {
        let ranges = self.voiced.get_or_insert_with(Vec::new);
        if !voiced || kept.is_empty() {
            return;
        }
        match ranges.last_mut() {
            Some(last) if last.end >= kept.start => last.end = last.end.max(kept.end),
            _ => ranges.push(kept),
        }
    }

    /// [`Timeline::note_kept`] for a recording without voice activity
    /// detection, where `voiced` says only how loud the frame was
    /// ([`as_loud_as_a_voice`]): nobody heard a voice in it.
    pub fn note_kept_by_level(&mut self, kept: Range<usize>, voiced: bool) {
        self.by_level = true;
        self.note_kept(kept, voiced);
    }

    /// Whether a voice activity detector judged the samples it notes: not
    /// where they were judged by their level alone
    /// ([`Timeline::note_kept_by_level`]), nor where nobody noted them.
    pub fn judged_by_detector(&self) -> bool {
        self.voiced.is_some() && !self.by_level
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

    /// How many of the kept samples lie in frames the detector heard a
    /// voice in; `None` where nobody noted it (a recording from elsewhere).
    pub fn voiced_samples(&self) -> Option<usize> {
        self.voiced
            .as_ref()
            .map(|voiced| voiced.iter().map(ExactSizeIterator::len).sum())
    }

    /// Whether nothing was noted (a recording that came from elsewhere).
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Whether a voice was heard in `range` of `samples`, the recording
    /// this timeline was noted for: in a frame the detector heard a voice
    /// in; where nobody noted that, in a stretch of [`FALLBACK_FRAME`] as
    /// loud as [`FALLBACK_LEVEL`], whatever else the recording holds.
    pub fn voice_in(&self, samples: &[f32], range: Range<usize>) -> bool {
        let range = range.start.min(samples.len())..range.end.min(samples.len());
        if range.is_empty() {
            return false;
        }
        match &self.voiced {
            Some(voiced) => voiced
                .iter()
                .any(|heard| heard.start < range.end && range.start < heard.end),
            None => as_loud_as_a_voice(&samples[range]),
        }
    }
}

/// Whether `samples` hold a voice by their level alone, where no detector
/// judged them: a stretch of [`FALLBACK_FRAME`] as loud as
/// [`FALLBACK_LEVEL`].
pub fn as_loud_as_a_voice(samples: &[f32]) -> bool {
    let floor = f64::from(FALLBACK_LEVEL) * f64::from(FALLBACK_LEVEL);
    samples.chunks(FALLBACK_FRAME).any(|frame| {
        frame
            .iter()
            .map(|sample| f64::from(*sample) * f64::from(*sample))
            .sum::<f64>()
            / frame.len() as f64
            >= floor
    })
}

/// A text piece as the cut sees it: when its key was pressed and its place
/// in the recording, `None` for one collected before the recording began.
/// Before [`settle`], the place of the press; after it, the cut it
/// stands at: 0 before what was spoken, the recording's length behind it.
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

/// A recording's parts and where each piece stands in it ([`plan`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub parts: Vec<PlannedPart>,
    /// The pieces in the order given, each at its cut ([`settle`]).
    pub places: Vec<PiecePlace>,
}

/// The parts of `samples`, a recording begun at `began_ms`, for `pieces`
/// pressed at their places (in any order), with the `timeline` the sink
/// noted: [`settle`], then [`parts_at`].
pub fn plan(samples: &[f32], began_ms: i64, pieces: &[PiecePlace], timeline: &Timeline) -> Plan {
    let places = settle(samples, pieces, timeline);
    Plan {
        parts: parts_at(samples.len(), began_ms, &places),
        places,
    }
}

/// Where each of `pieces`, pressed at its place in `samples`, stands: at a
/// cut between two samples, in the order of their presses. A piece no voice
/// was heard before (`Timeline::voice_in`) stands at 0, before what was
/// spoken; one pressed once all was kept, or with no voice heard after its
/// press or after its cut, at the end, behind it; one pressed
/// with no voice heard since the cut before it, at that cut, so that two
/// presses in one pause share one cut; any other at a pause near its press
/// ([`quiet_cut`]), moved to the cut before or the end where that leaves no
/// voice between them. Every part between two cuts then holds a voice; a
/// piece collected before the recording (`None`) stays as it is.
pub fn settle(samples: &[f32], pieces: &[PiecePlace], timeline: &Timeline) -> Vec<PiecePlace> {
    let len = samples.len();
    let voice = |range: Range<usize>| timeline.voice_in(samples, range);
    let mut order: Vec<usize> = (0..pieces.len())
        .filter(|index| pieces[*index].place.is_some())
        .collect();
    order.sort_by_key(|index| (pieces[*index].taken_at_ms, *index));
    let mut settled = pieces.to_vec();
    let mut before = 0;
    for index in order {
        let press = pieces[index].place.unwrap_or(len).min(len);
        let near = press.min(before)..press.max(before);
        let mut cut = if press >= len || !voice(press..len) {
            len
        } else if voice(near) {
            quiet_cut(samples, press, before..len).max(before)
        } else {
            before
        };
        if !voice(before..cut) {
            cut = before;
        }
        if !voice(cut..len) {
            cut = len;
        }
        settled[index].place = Some(cut);
        before = cut;
    }
    settled
}

/// The parts of a recording of `len` samples begun at `began_ms`, cut
/// exactly at `places`, settled pieces ([`settle`]) or those History keeps:
/// a part begins at each place inside the recording, and counts as begun at
/// the press of the last piece that stands there; pieces at 0 make the
/// first part begin with them, so that they go before it. Without a place
/// inside, one part: the whole recording. The parts cover every sample
/// exactly once, in order, none of them empty unless the recording is.
pub fn parts_at(len: usize, began_ms: i64, places: &[PiecePlace]) -> Vec<PlannedPart> {
    let mut cuts: Vec<(usize, i64)> = places
        .iter()
        .filter_map(|piece| piece.place.map(|place| (place.min(len), piece.taken_at_ms)))
        .collect();
    cuts.sort();
    let mut from_ms = cuts
        .iter()
        .filter(|(place, _)| *place == 0)
        .map(|(_, at)| *at)
        .fold(began_ms, i64::max);
    let mut parts = Vec::with_capacity(cuts.len() + 1);
    let mut start = 0;
    for (place, at) in cuts {
        if place == 0 || place >= len {
            continue;
        }
        if place > start {
            parts.push(PlannedPart {
                samples: start..place,
                from_ms,
            });
            start = place;
        }
        from_ms = from_ms.max(at);
    }
    parts.push(PlannedPart {
        samples: start..len,
        from_ms,
    });
    parts
}

/// `part` as it is transcribed: padded with silence to [`PADDED_SAMPLES`]
/// where it is shorter than [`SHORT_PART_SAMPLES`], as a short recording.
pub fn padded(mut part: Vec<f32>) -> Vec<f32> {
    if !part.is_empty() && part.len() < SHORT_PART_SAMPLES {
        part.resize(PADDED_SAMPLES, 0.0);
    }
    part
}

/// Where to cut `samples` for a press at `place`, within `allowed`, looking
/// [`SEARCH_MS`] on either side of the press at stretches of [`QUIET_MS`]:
/// of those as quiet as a pause, a thousandth of the energy of the loudest
/// within reach or less (−30 dB), the nearest to the press, whatever its
/// noise; where none is, the quietest, its loudness weighed by its distance
/// (up to twice at the edge of the reach). The cut lies in the middle of
/// the stretch; where the recording is too short around the press for a
/// stretch, at the press itself.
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
    // Each stretch: its energy, its middle and its distance to the press.
    let mut stretches = Vec::new();
    let mut offset = 0;
    while offset + window <= to - from {
        let middle = from + offset + window / 2;
        stretches.push((
            sums[offset + window] - sums[offset],
            middle,
            middle.abs_diff(place),
        ));
        offset += step;
    }
    let loudest = stretches
        .iter()
        .map(|(energy, _, _)| *energy)
        .fold(0.0, f64::max);
    let nearest_pause = stretches
        .iter()
        .filter(|(energy, _, _)| *energy <= loudest * QUIET_SHARE)
        .min_by(|a, b| a.2.cmp(&b.2).then(a.0.total_cmp(&b.0)));
    if let Some((_, middle, _)) = nearest_pause {
        return *middle;
    }
    // No pause within reach: a stretch twice as far counts as a little
    // louder, so that of two lulls the nearer one wins.
    let reach = samples_of(SEARCH_MS) as f64;
    stretches
        .iter()
        .min_by(|a, b| {
            let score = |s: &(f64, usize, usize)| s.0 * (1.0 + s.2 as f64 / reach);
            score(a).total_cmp(&score(b)).then(a.2.cmp(&b.2))
        })
        .map_or(place, |(_, middle, _)| *middle)
}

#[cfg(test)]
mod tests;
