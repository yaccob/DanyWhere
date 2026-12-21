//! DanyWhere: the app's own feedback sound in a recording. The start sound
//! plays once the microphone sends its first audio, and the instruction
//! sound right after an instruction's key, both from the computer's own
//! loudspeaker: the microphone hears them, and Earshot takes a marimba
//! stroke for a voice for up to a second (measured 2026-12-17). So a
//! pause with only the sound in it would count as said.
//!
//! [`voice_of`] finds the sound as it was played (the file, at its
//! pitch) in a section's samples, wherever it arrived, and says whether
//! anything but the sound is there: the energy outside the bands the
//! sound fills ([`Limits`]), which the sound and its room leave almost
//! empty and a voice's harmonics and consonants fill. The first rule (a
//! filter of 16 ms, never released) took the fitted sound out and let the
//! detector judge the rest; a room's echo, longer than the fit, stayed in
//! the band of the sound's fundamental, and the detector took it for a
//! voice (2026-12-17). The fit stays for where the sound was heard
//! ([`HEARD_SHARE`]) and for a sound that fills every band (the Pop
//! theme), which is judged as the first rule judged it. It is used for
//! that decision only, beside a spoken instruction's key (the section
//! before it and the instruction's own, [`OwnSoundPlace::Instruction`])
//! and, with a stricter limit, for an ordinary dictation
//! ([`OwnSoundPlace::Dictation`]); the recording stays as it is, in
//! History too.
//!
//! What it can cost: a short word said quietly into the sound, 20 dB and
//! more below it, may count as a pause (9 of 372 pieces of real words laid
//! over the real sound beside an instruction's key, 7 in an ordinary
//! dictation; the first rule: 7). A room's steady noise above the limit
//! (a loud room or a quiet loudspeaker) counts only where a frame rises
//! above the section's own floor there ([`OVER_FLOOR`]); a room whose
//! noise wavers that much, or a loud sound that leaves more than
//! [`HIGHEST_LIMIT_DBFS`] outside its bands, still lets the sound alone
//! count as said.

use std::path::Path;
use std::sync::{mpsc, Arc};

use rustfft::num_complex::{Complex32, Complex64};
use rustfft::FftPlanner;

use crate::audio_toolkit::audio::{CaptureSink, CaptureVad};
use crate::audio_toolkit::vad::{
    frames_for_duration_ms, VoiceActivityDetector, VAD_OFFLINE_HANGOVER_MS,
    VAD_STREAMING_HANGOVER_MS,
};
use danywhere_core::decode_policy::VadPolicy;
use danywhere_core::dictation_flow::ports::OWN_SOUND_ECHO_MS;
use handy_recorder::{AudioChunk, Sink};

const RATE: usize = 16_000;

/// How far into a section the sound may have arrived, in samples: the
/// microphone's and the loudspeaker's latency, a Bluetooth headset's too.
const SEARCH: usize = 2 * RATE;

/// The filter's taps before and after the sound's best place: 2 ms early
/// (the pitch's resampling) and 16 ms late (the loudspeaker's ringing and
/// the room's first reflections). 288 taps beside a sound of half a
/// second: too few to shape it into a word.
const TAPS_BEFORE: usize = 32;
const TAPS_AFTER: usize = 256;

/// The least share of a section's energy, where the sound lies, that the
/// fitted sound explains for it to count as heard. Heard from the
/// loudspeaker alone it explains 0.98 and more of it (the tests'
/// recordings; 0.98 alike on a MacBook Pro); where the microphone didn't
/// hear it, a voice's harmonics let the filter explain up to a third,
/// and taking that out would only shave the edges of a word. A word
/// louder than the sound leaves less than this too: it is speech anyway.
const HEARD_SHARE: f64 = 0.6;

/// How far past the sound's end the voice it set off may reach, in
/// samples: the detector's own memory and a room's echo. The sound
/// accounts for at most its own length and this, which the flow counts on
/// when it decides not to look for it (`Recording::could_be_only_own_sound`).
const AFTER: usize = OWN_SOUND_ECHO_MS * RATE / 1000;

/// `sound` (16 kHz mono) as rodio plays it `semitones` higher: read faster,
/// so higher and shorter.
pub fn at_pitch(sound: &[f32], semitones: f32) -> Vec<f32> {
    let speed = 2f32.powf(semitones / 12.0);
    if !speed.is_finite() || speed <= 0.0 || (speed - 1.0).abs() < 1e-6 {
        return sound.to_vec();
    }
    let len = (sound.len() as f32 / speed) as usize;
    (0..len)
        .map(|i| {
            let at = i as f32 * speed;
            let j = at as usize;
            let a = sound.get(j).copied().unwrap_or(0.0);
            let b = sound.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * (at - j as f32)
        })
        .collect()
}

/// How long the sound file at `path` plays at `semitones`, in
/// milliseconds, from its header alone: nothing is decoded. `None` where
/// the header doesn't say.
pub fn length_ms(path: &Path, semitones: f32) -> Option<usize> {
    let file = std::fs::File::open(path).ok()?;
    let source = symphonia::core::io::MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = symphonia::core::probe::Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let format = symphonia::default::get_probe()
        .format(&hint, source, &Default::default(), &Default::default())
        .ok()?
        .format;
    let params = &format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)?
        .codec_params;
    let frames = params.n_frames?;
    let rate = u64::from(params.sample_rate?.max(1));
    let speed = 2f64.powf(f64::from(semitones) / 12.0);
    if !speed.is_finite() || speed <= 0.0 {
        return None;
    }
    // Rounded up: a sound taken for longer than it is only looks more often.
    Some(((frames * 1000).div_ceil(rate) as f64 / speed).ceil() as usize)
}

/// The sound file at `path` as it plays at `semitones`, 16 kHz mono;
/// `None` where it can't be read.
pub fn played(path: &Path, semitones: f32) -> Option<Vec<f32>> {
    match crate::audio_toolkit::decode_audio_file(path) {
        Ok(sound) => Some(at_pitch(&sound, semitones)),
        Err(error) => {
            log::debug!("The own sound can't be read to be looked for: {error}");
            None
        }
    }
}

/// How a section is judged once the sound is found in it ([`voice_by`]):
/// what [`voice_of`] does, and what the measurements compare it with
/// (`own_sound/measure.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rule {
    /// The filter's taps after the sound's place: how much of the
    /// loudspeaker's ringing and the room's echo it fits.
    pub taps_after: usize,
    /// Who says whether a voice is there beside the sound.
    pub judge: Judge,
}

/// Who says whether a voice is there beside the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Judge {
    /// The recording's detector on what is left once the fitted sound is
    /// taken out: what the first rule (a filter of 16 ms, never released)
    /// did, for the measurements only. A room's
    /// echo, longer than the fit, is left in the band of the sound's
    /// fundamental, and the detector takes it for a voice.
    #[cfg(test)]
    Detector,
    /// No detector: the energy outside the bands the sound fills
    /// ([`Limits`]).
    Free(Limits),
}

/// When the energy outside the bands the sound fills holds a voice: in
/// frames of [`WINDOW`] samples every [`HOP`], between 100 Hz and 4 kHz,
/// the frames above a limit `below_sound_db` under the sound's loudest
/// frame where it was found (16 ms, all frequencies), never above
/// [`HIGHEST_LIMIT_DBFS`], [`LEAST_FRAMES`] of them over the section,
/// not necessarily in a row, and each also `over_floor` times the
/// section's own floor there ([`section_floor`]). Nothing is taken out of
/// the section first. The sound and its echo leave almost nothing there
/// (more than 30 dB below the sound in real starts, 2026-12-17), a
/// voice's harmonics and consonants reach far beyond them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Limits {
    pub below_sound_db: f32,
    /// How many times the section's own floor outside the bands a frame
    /// must reach besides the limit, in power: 0 for any. Where the
    /// sound is quiet, its limit lies near a room's noise, and the noise
    /// alone, wavering a little, filled the frames a voice needs (a
    /// quiet sound in a room's noise of −60 dBFS, measured with made-up
    /// rooms, 2026-12-21: most of the starts still counted as said).
    pub over_floor: f32,
}

/// The frames above the limit a voice holds: 136 ms of them. A key's
/// click is shorter.
const LEAST_FRAMES: usize = 17;

/// Beside a spoken instruction's key, the section before it and the
/// instruction's own: the wider setting. A word made up from a pause
/// there is the more frequent harm, since the instruction works on it;
/// measured on 275 real starts with the sound alone and 372 pieces of
/// real words laid over the real sound (2026-12-17): 245 starts
/// recognized, 9 words lost (the first rule, a filter of 16 ms, never
/// released: 99 and 7).
pub(crate) const BESIDE_INSTRUCTION: Limits = Limits {
    below_sound_db: 39.0,
    over_floor: OVER_FLOOR,
};

/// A frame counts only where it reaches twice (3 dB above) the section's
/// own floor outside the sound's bands. Measured with made-up rooms of
/// −70 to −55 dBFS of noise (`own_sound/floor_measure.rs`, 2026-12-21):
/// of 544 starts with the sound alone, 108 instead of 136 count as said
/// beside an instruction's key and 170 instead of 223 in a dictation, the
/// quiet sounds (−27 to −21 dBFS) 36 instead of 70 and 70 instead of 116;
/// of 5808 short words beside the sound none more is lost than without
/// it. A higher factor, or a floor over longer stretches, loses words in
/// a loud room.
const OVER_FLOOR: f32 = 2.0;

/// The section's floor is the quietest stretch of this many frames in a
/// row, on average: 64 ms.
const FLOOR_FRAMES: usize = 5;

/// The limit never lies above this, in dBFS of a frame: a loud
/// loudspeaker beside a quiet voice would otherwise put the voice below
/// it.
const HIGHEST_LIMIT_DBFS: f32 = -55.0;

/// The bands the sound fills: every one of [`WINDOW`]'s bins (31 Hz)
/// that comes within this of the sound's strongest at any moment, with
/// its neighbours.
const BANDS_WITHIN_DB: f32 = 40.0;

/// The frames the sound's bands and a section's energy are measured in:
/// 32 ms every 8 ms, under a square-root Hann window.
const WINDOW: usize = 512;
const HOP: usize = 128;

/// The least share of the bands between 450 Hz and 4 kHz the sound must
/// leave free to judge by: a sound that fills nearly all of them (the
/// Pop theme's, which fill them all, a person's own sound that is a
/// noise or a voice) leaves nothing to tell a voice by, and it is judged
/// as the first rule judged it: the detector on what is left once the fitted
/// sound is out. Our marimba sounds leave 0.49 (B4) and 0.69 (E4) free.
const LEAST_FREE_SHARE: f32 = 0.25;

/// In an ordinary dictation, without an instruction's key: the strict
/// setting. A word lost there would be the whole dictation; measured as
/// above: 209 starts recognized, 7 words lost, as many as the first rule lost
/// beside the instruction's key.
pub(crate) const IN_A_DICTATION: Limits = Limits {
    below_sound_db: 42.0,
    over_floor: OVER_FLOOR,
};

/// Where a section is judged beside the app's own sound: the core's
/// place, one type for the flow that asks and the rule that answers.
pub use danywhere_core::dictation_flow::ports::OwnSoundPlace;

/// What [`voice_of`] does `beside`.
pub(crate) fn rule(beside: OwnSoundPlace) -> Rule {
    Rule {
        taps_after: TAPS_AFTER,
        judge: Judge::Free(match beside {
            OwnSoundPlace::Instruction => BESIDE_INSTRUCTION,
            OwnSoundPlace::Dictation => IN_A_DICTATION,
        }),
    }
}

/// How many milliseconds of the voice the recording's detector hears in
/// `samples` the `sound` accounts for: all it hears in the part looked
/// at (as far as the sound's length and [`AFTER`] reach), where nothing
/// outside the sound's bands holds a voice ([`Limits`]), else `None`;
/// where the sound leaves too little free to judge by
/// ([`LEAST_FREE_SHARE`]), as the first rule judged it.
/// `None` too where there is nothing to look for, the sound wasn't heard
/// ([`HEARD_SHARE`]: headphones, a muted or quiet loudspeaker) or the
/// detector failed; the detector's word stands then.
pub fn voice_of(samples: &[f32], sound: &[f32], beside: OwnSoundPlace) -> Option<usize> {
    voice_by(samples, sound, rule(beside))
}

/// [`voice_of`] by `rule`.
pub(crate) fn voice_by(samples: &[f32], sound: &[f32], rule: Rule) -> Option<usize> {
    if samples.is_empty() || sound.iter().all(|s| *s == 0.0) {
        return None;
    }
    // Only where the sound can lie: the voice after it is the same with
    // and without it, and a long dictation costs no more than a short one.
    let samples = &samples[..samples.len().min(SEARCH + sound.len() + AFTER)];
    let taken = taken_out(samples, sound, rule.taps_after);
    if taken.share < HEARD_SHARE {
        return None;
    }
    let most = (sound.len() + AFTER) * 1000 / RATE;
    // What the first rule did: the detector on what is left once the
    // fitted sound is out.
    let by_detector = || {
        Some(
            voice_in(samples)?
                .saturating_sub(voice_in(&taken.rest)?)
                .min(most),
        )
    };
    match rule.judge {
        #[cfg(test)]
        Judge::Detector => by_detector(),
        Judge::Free(limits) => {
            let bands = bands_of(sound);
            if free_share(&bands) < LEAST_FREE_SHARE {
                return by_detector();
            }
            let limit = (sound_db(samples, sound, taken.place) - limits.below_sound_db)
                .min(HIGHEST_LIMIT_DBFS);
            let above = above_limit(&free_levels(samples, &bands), limit, limits);
            if above >= LEAST_FRAMES {
                return None;
            }
            // Nothing beside the sound: it accounts for the voice the
            // detector hears in the part looked at, never for a word
            // said after it.
            Some(voice_in(samples)?.min(most))
        }
    }
}

/// How many of `levels` (dBFS) lie above `limit` and reach
/// `limits.over_floor` times the section's floor.
fn above_limit(levels: &[f32], limit: f32, limits: Limits) -> usize {
    let floor = section_floor(levels);
    levels
        .iter()
        .map(|level| power(*level))
        .filter(|p| *p > power(limit) && *p >= limits.over_floor * floor)
        .count()
}

fn power(db: f32) -> f32 {
    10f32.powf(db / 10.0)
}

/// The section's floor outside the sound's bands, in power: its quietest
/// [`FLOOR_FRAMES`] frames in a row, on average; the whole section's
/// where it is shorter. A voice lies above it, a room's steady noise on
/// it; a section with nothing but a voice in it has it at the voice's
/// quietest moment, which a voice's frames still reach, and the limit
/// at the sound decides as before.
pub(crate) fn section_floor(levels: &[f32]) -> f32 {
    if levels.is_empty() {
        return 0.0;
    }
    let powers: Vec<f32> = levels.iter().map(|db| power(*db)).collect();
    powers
        .windows(FLOOR_FRAMES.min(powers.len()))
        .map(|w| w.iter().sum::<f32>() / w.len() as f32)
        .fold(f32::INFINITY, f32::min)
}

/// The bins of a [`WINDOW`]-long spectrum `sound` fills
/// ([`BANDS_WITHIN_DB`]), with their neighbours.
pub(crate) fn bands_of(sound: &[f32]) -> Vec<bool> {
    let bins = WINDOW / 2 + 1;
    let mut strongest = vec![0f32; bins];
    for power in spectra(sound) {
        for (s, p) in strongest.iter_mut().zip(power) {
            *s = s.max(p);
        }
    }
    let loudest = strongest.iter().fold(0f32, |m, p| m.max(*p));
    let floor = loudest * 10f32.powf(-BANDS_WITHIN_DB / 10.0);
    (0..bins)
        .map(|k| {
            loudest > 0.0
                && strongest[k.saturating_sub(1)..(k + 2).min(bins)]
                    .iter()
                    .any(|p| *p >= floor)
        })
        .collect()
}

/// The share of the bins between 450 Hz and 4 kHz that `bands` leave
/// free.
pub(crate) fn free_share(bands: &[bool]) -> f32 {
    let hz = RATE as f32 / WINDOW as f32;
    let range = (450.0 / hz).ceil() as usize..=(4_000.0 / hz).floor() as usize;
    let all = range.clone().count();
    let free = range.filter(|k| !bands[*k]).count();
    free as f32 / all as f32
}

/// Each frame's power spectrum (one-sided, [`WINDOW`]), scaled so that
/// its sum is the frame's mean square.
fn spectra(signal: &[f32]) -> Vec<Vec<f32>> {
    let window: Vec<f32> = (0..WINDOW)
        .map(|i| (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos()).sqrt())
        .collect();
    let scale = 1.0 / (WINDOW as f32 * window.iter().map(|w| w * w).sum::<f32>());
    let fft = FftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let mut buffer = vec![Complex32::new(0.0, 0.0); WINDOW];
    (0..signal.len().saturating_sub(WINDOW / 2))
        .step_by(HOP)
        .map(|start| {
            for (i, slot) in buffer.iter_mut().enumerate() {
                let sample = signal.get(start + i).copied().unwrap_or(0.0);
                *slot = Complex32::new(sample * window[i], 0.0);
            }
            fft.process(&mut buffer);
            (0..=WINDOW / 2)
                .map(|k| {
                    let both = if k == 0 || k == WINDOW / 2 { 1.0 } else { 2.0 };
                    buffer[k].norm_sqr() * both * scale
                })
                .collect()
        })
        .collect()
}

/// Each frame's level in dBFS between 100 Hz and 4 kHz outside `bands`.
fn free_levels(signal: &[f32], bands: &[bool]) -> Vec<f32> {
    let hz = RATE as f32 / WINDOW as f32;
    let range = (100.0 / hz).ceil() as usize..=(4_000.0 / hz).floor() as usize;
    spectra(signal)
        .into_iter()
        .map(|power| {
            let sum: f32 = range.clone().filter(|k| !bands[*k]).map(|k| power[k]).sum();
            10.0 * sum.max(1e-15).log10()
        })
        .collect()
}

/// The loudest 16 ms of `samples` where `sound` was found at `place`, in
/// dBFS, over all frequencies. Where a voice misleads the search to a
/// quiet place, this is low, and so is the limit: the voice counts.
fn sound_db(samples: &[f32], sound: &[f32], place: isize) -> f32 {
    let from = place.clamp(0, samples.len() as isize) as usize;
    let to = (place + sound.len() as isize).clamp(0, samples.len() as isize) as usize;
    let loudest = samples[from..to]
        .chunks(256)
        .map(|frame| frame.iter().map(|s| s * s).sum::<f32>() / 256.0)
        .fold(0f32, f32::max);
    10.0 * loudest.max(1e-15).log10()
}

/// What [`taken_out`] gives.
struct Taken {
    /// The section without the fitted sound.
    rest: Vec<f32>,
    /// The share of the section's energy where the sound lies that it
    /// explained.
    share: f64,
    /// Where the sound begins in the section.
    place: isize,
}

/// `samples` with `sound` taken out, and the share of their energy where
/// the sound lies that it explained: placed where it is most alike, and
/// shaped by the filter of `taps_after` taps after its place (and
/// [`TAPS_BEFORE`] before it) that makes it most like `samples` there,
/// by least squares (the loudspeaker's and the microphone's colour, the
/// room's reflections, the volume). The filter is short beside the
/// sound, so it can't shape the sound into a word said beside it.
fn taken_out(samples: &[f32], sound: &[f32], taps_after: usize) -> Taken {
    let taps = TAPS_BEFORE + taps_after;
    let n = (samples.len() + sound.len() + taps).next_power_of_two();
    let mut planner = FftPlanner::<f64>::new();
    let forward = planner.plan_fft_forward(n);
    let inverse = planner.plan_fft_inverse(n);
    let spectrum = |signal: &mut dyn Iterator<Item = f64>| {
        let mut buffer = vec![Complex64::new(0.0, 0.0); n];
        for (slot, sample) in buffer.iter_mut().zip(signal) {
            slot.re = sample;
        }
        forward.process(&mut buffer);
        buffer
    };
    let back = |mut buffer: Vec<Complex64>| {
        inverse.process(&mut buffer);
        buffer
            .into_iter()
            .map(|c| c.re / n as f64)
            .collect::<Vec<f64>>()
    };
    let x = spectrum(&mut samples.iter().map(|s| f64::from(*s)));
    let s = spectrum(&mut sound.iter().map(|s| f64::from(*s)));
    // cross[lag] = Σ samples[lag + j] · sound[j], a negative lag at n + lag.
    let cross = back(x.iter().zip(&s).map(|(a, b)| a * b.conj()).collect());
    let auto = back(
        s.iter()
            .map(|b| Complex64::new(b.norm_sqr(), 0.0))
            .collect(),
    );
    let at = |lag: isize| cross[lag.rem_euclid(n as isize) as usize];
    let place = best_place(samples, sound, &at);
    let ridge = auto[0] * 1e-4 + 1e-12;
    let mut toeplitz: Vec<f64> = auto[..taps].to_vec();
    toeplitz[0] += ridge;
    let right: Vec<f64> = (0..taps)
        .map(|tap| at(place + tap as isize - TAPS_BEFORE as isize))
        .collect();
    let filter = levinson(&toeplitz, &right);
    // The fitted sound: the sound through the filter, from its first tap on.
    let mut f = vec![Complex64::new(0.0, 0.0); n];
    for (slot, weight) in f.iter_mut().zip(&filter) {
        slot.re = *weight;
    }
    forward.process(&mut f);
    let fitted = back(f.iter().zip(&s).map(|(a, b)| a * b).collect());
    let first = place - TAPS_BEFORE as isize;
    let fitted: Vec<f32> = (0..samples.len())
        .map(|i| {
            usize::try_from(i as isize - first)
                .ok()
                .and_then(|j| fitted.get(j))
                .copied()
                .unwrap_or(0.0) as f32
        })
        .collect();
    let rest: Vec<f32> = samples.iter().zip(&fitted).map(|(x, f)| x - f).collect();
    let from = first.clamp(0, samples.len() as isize) as usize;
    let to =
        (place + (sound.len() + taps_after) as isize).clamp(0, samples.len() as isize) as usize;
    let energy = |of: &[f32]| {
        of.iter()
            .map(|s| f64::from(*s) * f64::from(*s))
            .sum::<f64>()
    };
    let before = energy(&samples[from..to]);
    let share = if before > 0.0 {
        1.0 - energy(&rest[from..to]) / before
    } else {
        0.0
    };
    Taken { rest, share, place }
}

/// Solves `T · x = right` for the symmetric Toeplitz matrix `T` whose
/// first row is `row` (positive definite: the ridge keeps it so), by
/// Levinson's recursion: the square of the taps' number in steps, where
/// elimination would take its cube.
fn levinson(row: &[f64], right: &[f64]) -> Vec<f64> {
    let n = right.len();
    let mut forward = vec![1.0 / row[0]];
    let mut x = vec![right[0] / row[0]];
    for k in 1..n {
        let error: f64 = (0..k).map(|i| row[k - i] * forward[i]).sum();
        let scale = 1.0 / (1.0 - error * error);
        let mut next = vec![0.0; k + 1];
        for i in 0..k {
            next[i] += forward[i] * scale;
            next[i + 1] -= error * forward[k - 1 - i] * scale;
        }
        forward = next;
        let missing = right[k] - (0..k).map(|i| row[k - i] * x[i]).sum::<f64>();
        x.push(0.0);
        for i in 0..=k {
            x[i] += missing * forward[k - i];
        }
    }
    x
}

/// Where `sound` begins in `samples` (it may have begun before them): the
/// lag of the largest normalized cross-correlation (`cross`), within
/// [`SEARCH`].
fn best_place(samples: &[f32], sound: &[f32], cross: &dyn Fn(isize) -> f64) -> isize {
    // The energy of `samples` under the sound at each lag.
    let mut energy = vec![0f64; samples.len() + 1];
    for (i, sample) in samples.iter().enumerate() {
        energy[i + 1] = energy[i] + f64::from(*sample) * f64::from(*sample);
    }
    let score = |lag: isize| {
        let from = lag.clamp(0, samples.len() as isize) as usize;
        let to = (lag + sound.len() as isize).clamp(0, samples.len() as isize) as usize;
        let under = energy[to] - energy[from.min(to)];
        let c = cross(lag);
        c * c / (under + 1e-9)
    };
    let earliest = -(sound.len() as isize / 2);
    let latest = SEARCH.min(samples.len()) as isize;
    (earliest..latest)
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap_or(0)
}

/// The voice, in milliseconds, a recording's sink and detector hear in
/// `samples`, judged as the section before an instruction's key is;
/// `None` where the detector can't be made.
fn voice_in(samples: &[f32]) -> Option<usize> {
    let detector = match crate::recorder::create_smoothed_detector() {
        Ok(detector) => detector,
        Err(error) => {
            log::warn!("The own sound isn't looked for: no detector: {error}");
            return None;
        }
    };
    let frame = detector.frame_samples();
    let vad = CaptureVad::new(
        Box::new(detector),
        frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, frame),
        frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, frame),
    );
    let (ready, _ready) = mpsc::channel();
    let mut sink = CaptureSink::new(
        vad,
        VadPolicy::Offline,
        Arc::new(|_| {}),
        Arc::new(|_: &[f32]| {}),
        ready,
    );
    let mut whole = vec![0f32; frame];
    for chunk in samples.chunks(frame) {
        whole.fill(0.0);
        whole[..chunk.len()].copy_from_slice(chunk);
        sink.process_chunk(AudioChunk {
            samples: &whole,
            sample_rate: RATE as u32,
            channels: 1,
            valid_frames: chunk.len(),
        });
    }
    let heard = sink.finish();
    if !heard.heard_speech {
        return Some(0);
    }
    Some(heard.timeline.voiced_samples().unwrap_or(0) * 1000 / RATE)
}

#[cfg(test)]
mod candidates;
#[cfg(test)]
mod floor_measure;
#[cfg(test)]
mod instruction_measure;
#[cfg(test)]
mod measure;
#[cfg(test)]
mod scenes;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_toolkit::decode_audio_file;
    use danywhere_core::dictation_flow::ports::{HeardBefore, Recording};

    const FRAME: usize = 256;

    fn bundled(file: &str) -> Vec<f32> {
        decode_audio_file(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../resources")
                .join(file),
        )
        .expect("the bundled sound")
    }

    /// A quiet room's noise, the same on every run.
    fn room(len: usize) -> Vec<f32> {
        let mut state: u32 = 0x1234_5678;
        (0..len)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.002
            })
            .collect()
    }

    /// `what` added to `into` from `at` on, its loudest 16 ms at `level`
    /// dBFS.
    fn mix(into: &mut [f32], what: &[f32], at: usize, level: f32) {
        let power =
            |samples: &[f32]| samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
        let loudest = what.chunks(FRAME).map(power).fold(0.0, f32::max);
        let gain = 10f32.powf(level / 20.0) / loudest.sqrt();
        for (slot, sample) in into[at..].iter_mut().zip(what) {
            *slot += sample * gain;
        }
    }

    /// `heard` through a recording's sink and detector, cut at its end as
    /// a spoken instruction's key cuts it: the text section.
    fn recorded(heard: &[f32]) -> Recording {
        let detector = crate::recorder::create_smoothed_detector().expect("the detector");
        let (ready, _ready) = mpsc::channel();
        let mut sink = CaptureSink::new(
            CaptureVad::new(Box::new(detector), 29, 104),
            VadPolicy::Offline,
            Arc::new(|_| {}),
            Arc::new(|_: &[f32]| {}),
            ready,
        );
        let sections = sink.sections();
        for frame in heard.as_chunks::<FRAME>().0 {
            sink.process_chunk(AudioChunk {
                samples: frame,
                sample_rate: RATE as u32,
                channels: 1,
                valid_frames: FRAME,
            });
        }
        let section = sections.split().expect("the section before the key");
        Recording {
            samples: section.samples,
            input_silent: section.input_silent,
            speech: section.heard_speech,
            timeline: section.timeline,
        }
    }

    /// The start sound as the microphone hears it from the computer's own
    /// loudspeaker: `level` dBFS at its loudest 16 ms, 230 ms after the
    /// recording began (measured on a MacBook Pro on 2026-12-17: 211 to
    /// 246 ms, -20 dBFS), over a quiet room, then silence until the
    /// instruction's key after 1.3 s.
    fn the_sound_alone(file: &str, level: f32) -> (Recording, Vec<f32>) {
        let sound = bundled(file);
        let mut heard = room(81 * FRAME);
        mix(&mut heard, &sound, 3_680, level);
        (recorded(&heard), sound)
    }

    /// The sound's levels in the room of [`room`], whose noise lies about
    /// 35 dB below a sound at −30 dBFS outside its bands.
    const LEVELS: [f32; 5] = [-30.0, -25.0, -20.0, -15.0, -10.0];

    /// DanyWhere: where a room's noise outside the sound's bands lies
    /// above the limit (39 dB below a sound at −35 dBFS), its steady noise
    /// is no voice: a frame counts only above the section's own floor
    /// ([`OVER_FLOOR`]). A word said into that room beside the sound still
    /// counts.
    #[test]
    fn a_rooms_steady_noise_near_the_sound_is_no_voice() {
        let (recording, sound) = the_sound_alone("marimba_e4.wav", -35.0);
        assert_eq!(recording.heard_before_instruction(), HeardBefore::Speech);
        let beside = |recording: &Recording| {
            recording.heard_beside_own_sound(voice_of(
                &recording.samples,
                &sound,
                OwnSoundPlace::Instruction,
            ))
        };
        assert!(matches!(beside(&recording), HeardBefore::Pause { .. }));
        let mut heard = room(81 * FRAME);
        mix(&mut heard, &sound, 3_680, -35.0);
        mix(&mut heard, &sung(300), 3_680 + 4_000, -40.0);
        let with_word = recorded(&heard);
        assert_eq!(beside(&with_word), HeardBefore::Speech);
    }

    /// DanyWhere: nothing said before an instruction's key, only the start
    /// sound from the loudspeaker: a pause, whatever the sound's level.
    /// Found in use on 2026-12-17: the detector takes the marimba for a
    /// voice for 576 to 688 ms, the pause was transcribed, and the words
    /// Whisper made up went in instead of the collected text's translation.
    #[test]
    fn the_start_sound_from_the_loudspeaker_is_no_dictation() {
        let mut taken_for_speech = Vec::new();
        let mut detector_speech = 0;
        for file in ["marimba_e4.wav", "pop_e4.wav"] {
            for level in LEVELS {
                let (recording, sound) = the_sound_alone(file, level);
                if recording.heard_before_instruction() == HeardBefore::Speech {
                    detector_speech += 1;
                }
                let heard = recording.heard_beside_own_sound(voice_of(
                    &recording.samples,
                    &sound,
                    OwnSoundPlace::Instruction,
                ));
                if heard.is_transcribed() {
                    taken_for_speech.push((file, level));
                }
            }
        }
        assert!(
            detector_speech >= 5,
            "the detector alone takes the sound for speech: {detector_speech}"
        );
        assert!(
            taken_for_speech.is_empty(),
            "taken for a dictation: {taken_for_speech:?}"
        );
    }

    /// DanyWhere: the start sound with a room's echo, nothing said before
    /// the instruction's key: a pause. Measured on real starts
    /// (2026-12-17): what the first rule's fit (16 ms, never released) left
    /// of the sound was the room's echo in the band of the sound's
    /// fundamental, 16 to 18 dB below the sound, the detector heard a voice
    /// in it, and from about −24 dBFS on most such starts counted as said.
    /// Every theme's start sound at three pitches, echoes of 100 and 300 ms
    /// and the measured room, −27 to −9 dBFS: the marimba, whose fault it
    /// was, counts as said in no more than a few of them (the first rule:
    /// about half); the Pop theme fills every band and is judged as the
    /// first rule judged it, never worse.
    #[test]
    fn the_start_sound_with_a_rooms_echo_is_no_dictation() {
        let before = Rule {
            taps_after: TAPS_AFTER,
            judge: Judge::Detector,
        };
        let mut marimba = (0, 0, 0);
        let mut pop_worse = Vec::new();
        for file in ["marimba_e4.wav", "pop_e4.wav"] {
            for semitones in [-5.0, 0.0, 5.0] {
                let sound = at_pitch(&scenes::bundled(file), semitones);
                for room in [
                    scenes::Room::Fundamental { echo_ms: 100 },
                    scenes::Room::Fundamental { echo_ms: 300 },
                    scenes::Room::Measured,
                ] {
                    for level in [-27.0, -24.0, -21.0, -18.0, -15.0, -12.0, -9.0] {
                        let recording = scenes::the_sound_alone(&sound, room, level);
                        let said =
                            scenes::said(&recording, &sound, rule(OwnSoundPlace::Instruction));
                        let said_before = scenes::said(&recording, &sound, before);
                        if file.starts_with("marimba") {
                            marimba.0 += 1;
                            marimba.1 += usize::from(said_before);
                            marimba.2 += usize::from(said);
                        } else if said && !said_before {
                            pop_worse.push((semitones, room, level));
                        }
                    }
                }
            }
        }
        let (cases, said_before, said) = marimba;
        assert!(
            said_before >= cases / 3,
            "the first rule takes the marimba for speech: {said_before} of {cases}"
        );
        assert!(
            said * 12 <= cases,
            "the marimba taken for a dictation: {said} of {cases} (the first rule: {said_before})"
        );
        assert!(
            pop_worse.is_empty(),
            "Pop worse than the first rule: {pop_worse:?}"
        );
    }

    /// DanyWhere: where the sound is found at a quiet place, the limit tied
    /// to its level lies far below a voice beside it, and the voice counts:
    /// a word in the middle of the sound may mislead the search, and that
    /// errs on the side of speech.
    /// `rule(beside)` without the section's own floor: as the rule was before it.
    fn without_floor(beside: OwnSoundPlace) -> Rule {
        let Judge::Free(limits) = rule(beside).judge else {
            unreachable!("the rule judges by the free bands")
        };
        Rule {
            judge: Judge::Free(Limits {
                over_floor: 0.0,
                ..limits
            }),
            ..rule(beside)
        }
    }

    /// A quiet start sound in a room's noise: its limit lies near the
    /// noise, which filled the frames a voice needs.
    #[test]
    fn a_quiet_start_sound_in_a_rooms_noise_is_no_dictation() {
        for beside in [OwnSoundPlace::Instruction, OwnSoundPlace::Dictation] {
            let (mut cases, mut said_before, mut said) = (0, 0, 0);
            for (file, semitones) in [
                ("marimba_e4.wav", -5.0),
                ("marimba_e4.wav", 0.0),
                ("marimba_e4.wav", 5.0),
                ("marimba_b4.wav", 0.0),
            ] {
                let sound = at_pitch(&scenes::bundled(file), semitones);
                for room in [
                    scenes::Room::Measured,
                    scenes::Room::Fundamental { echo_ms: 100 },
                ] {
                    for level in [-27.0, -24.0, -21.0] {
                        for noise in [-65.0, -60.0, -55.0] {
                            let mut heard = scenes::heard_in(&sound, room, level, scenes::KEY_AT);
                            scenes::add(&mut heard, &scenes::room(scenes::KEY_AT, noise), 0);
                            let recording = scenes::recorded(&heard, scenes::KEY_AT);
                            cases += 1;
                            said_before += usize::from(scenes::said(
                                &recording,
                                &sound,
                                without_floor(beside),
                            ));
                            let now = scenes::said(&recording, &sound, rule(beside));
                            said += usize::from(now);
                        }
                    }
                }
            }
            eprintln!("{beside:?}: {said} of {cases} said (without the floor: {said_before})");
            assert!(
                said_before * 3 >= cases,
                "{beside:?}: the scenes no longer show the fault: {said_before} of {cases}"
            );
            assert!(
                said * 2 <= said_before,
                "{beside:?}: the sound alone taken for speech in {said} of {cases} \
                 (without the floor: {said_before})"
            );
        }
    }

    /// The other side: a quiet word in a loud room beside the sound is
    /// lost nowhere the rule without the floor keeps it.
    #[test]
    fn a_quiet_word_in_a_rooms_noise_stays_said_as_without_the_floor() {
        let sound = scenes::bundled("marimba_e4.wav");
        let mut lost = Vec::new();
        for (name, word) in scenes::made_up_words() {
            let word = scenes::at_level(&word, -35.0);
            for onset_ms in [0isize, 150] {
                let at = (scenes::SOUND_AT as isize + onset_ms * RATE as isize / 1000) as usize;
                let mut alone = scenes::room(scenes::KEY_AT, -70.0);
                scenes::add(&mut alone, &scenes::room(scenes::KEY_AT, -55.0), 0);
                scenes::add(&mut alone, &word, at);
                if scenes::recorded(&alone, scenes::KEY_AT).heard_before_instruction()
                    != HeardBefore::Speech
                {
                    continue;
                }
                for sound_level in [-27.0, -21.0, -15.0] {
                    let mut heard = alone.clone();
                    scenes::add(
                        &mut heard,
                        &scenes::heard_in(
                            &sound,
                            scenes::Room::Measured,
                            sound_level,
                            scenes::KEY_AT,
                        ),
                        0,
                    );
                    let recording = scenes::recorded(&heard, scenes::KEY_AT);
                    for beside in [OwnSoundPlace::Instruction, OwnSoundPlace::Dictation] {
                        if !scenes::said(&recording, &sound, rule(beside))
                            && scenes::said(&recording, &sound, without_floor(beside))
                        {
                            lost.push(format!("{beside:?} {name} {onset_ms} {sound_level}"));
                        }
                    }
                }
            }
        }
        assert!(lost.is_empty(), "lost by the floor: {lost:?}");
    }

    #[test]
    fn a_sound_found_at_a_quiet_place_leaves_a_voice_said() {
        let sound = scenes::bundled("marimba_e4.wav");
        let word = scenes::at_level(&scenes::voiced(400, 205.0, [480.0, 900.0, 2_500.0]), -30.0);
        let mut heard = scenes::room(scenes::KEY_AT, -70.0);
        scenes::add(&mut heard, &word, scenes::SOUND_AT + 2_000);
        // The sound itself at −53 dBFS, below the word.
        scenes::add(
            &mut heard,
            &scenes::at_level(&sound, -53.0),
            scenes::SOUND_AT,
        );
        let recording = scenes::recorded(&heard, scenes::KEY_AT);
        assert_eq!(recording.heard_before_instruction(), HeardBefore::Speech);
        assert_eq!(
            recording.heard_beside_own_sound(voice_of(
                &recording.samples,
                &sound,
                OwnSoundPlace::Instruction
            )),
            HeardBefore::Speech
        );
    }

    /// DanyWhere: the sound alone at the start, then, after more than the
    /// part looked at was kept (noises the detector let through, each
    /// with its hangover), a short word: said, before the key and in the
    /// instruction's own section. The sound accounts for no more voice
    /// than the detector hears in the part looked at.
    #[test]
    fn a_word_long_after_the_sound_stays_said() {
        let mut lost = Vec::new();
        for (file, beside) in [
            ("marimba_e4.wav", OwnSoundPlace::Instruction),
            ("marimba_b4.wav", OwnSoundPlace::Instruction),
            ("marimba_e4.wav", OwnSoundPlace::Dictation),
        ] {
            let sound = scenes::bundled(file);
            let sound_ms = sound.len() * 1000 / RATE;
            for word_ms in [250, 400] {
                let word = scenes::at_level(
                    &scenes::voiced(word_ms, 205.0, [750.0, 1_250.0, 2_600.0]),
                    -25.0,
                );
                for at_ms in [3_300, 3_400, 3_500, 4_000, 10_000] {
                    let at = at_ms * RATE / 1000;
                    let len = at + word.len() + 300 * RATE / 1000;
                    let mut samples = scenes::heard_in(&sound, scenes::Room::Measured, -15.0, len);
                    scenes::add(&mut samples, &word, at);
                    // As the sink notes it: the sound's 600 ms of voice and
                    // the word's.
                    let mut timeline = danywhere_core::piece_cuts::Timeline::default();
                    let sound_from = scenes::SOUND_AT;
                    timeline.note_kept(0..sound_from, false);
                    timeline.note_kept(sound_from..sound_from + 600 * RATE / 1000, true);
                    timeline.note_kept(at..at + word.len(), true);
                    let recording = Recording {
                        samples,
                        input_silent: false,
                        speech: true,
                        timeline,
                    };
                    let of_sound = recording
                        .could_be_only_own_sound(sound_ms)
                        .then(|| voice_of(&recording.samples, &sound, beside))
                        .flatten();
                    let before_key = recording.heard_beside_own_sound(of_sound);
                    let instruction = recording.speech_beside_own_sound(of_sound);
                    if before_key != HeardBefore::Speech || !instruction {
                        lost.push((file, word_ms, at_ms, before_key, instruction));
                    }
                }
            }
        }
        assert!(lost.is_empty(), "lost: {lost:?}");
    }

    /// DanyWhere: the other side of the echo: a made-up word said beside
    /// the start sound in the measured room, which the detector hears
    /// without the sound, stays said, before the sound, with it and after
    /// it, at −25 dBFS and louder. Quieter, 20 dB and more below the sound,
    /// a high voice's "o", whose energy lies near the marimba's bands, can
    /// be lost: the price the measurements set (2026-12-17).
    #[test]
    fn a_word_beside_the_start_sound_with_a_rooms_echo_stays_said() {
        let sound = scenes::bundled("marimba_e4.wav");
        let mut lost = Vec::new();
        for (name, word) in scenes::made_up_words() {
            for word_level in [-25.0, -15.0] {
                let word = scenes::at_level(&word, word_level);
                for onset_ms in [-150isize, 0, 150, 300] {
                    let at = (scenes::SOUND_AT as isize + onset_ms * RATE as isize / 1000) as usize;
                    let mut alone = scenes::room(scenes::KEY_AT, -70.0);
                    scenes::add(&mut alone, &word, at);
                    if scenes::recorded(&alone, scenes::KEY_AT).heard_before_instruction()
                        != HeardBefore::Speech
                    {
                        continue;
                    }
                    for sound_level in [-21.0, -15.0, -9.0] {
                        let mut heard = alone.clone();
                        scenes::add(
                            &mut heard,
                            &scenes::heard_in(
                                &sound,
                                scenes::Room::Measured,
                                sound_level,
                                scenes::KEY_AT,
                            ),
                            0,
                        );
                        let recording = scenes::recorded(&heard, scenes::KEY_AT);
                        if !scenes::said(&recording, &sound, rule(OwnSoundPlace::Instruction)) {
                            lost.push(format!("{name} {word_level} {onset_ms} {sound_level}"));
                        }
                    }
                }
            }
        }
        assert!(lost.is_empty(), "lost: {lost:?}");
    }

    /// DanyWhere: an ordinary dictation, without an instruction's key, in
    /// which only the start sound was heard, in the measured room (240
    /// echoes up to 350 ms, a quiet noise), the sound at −22 and −15 dBFS
    /// five semitones below and above the factory pitch: only the sound, by
    /// the strict place's limit, so nothing of it is transcribed
    /// (`dictation_flow::ports::only_own_sound_in_dictation`).
    #[test]
    fn the_start_sound_alone_in_an_ordinary_dictation_is_no_dictation() {
        let mut said = Vec::new();
        for semitones in [-5.0, 5.0] {
            let sound = at_pitch(&scenes::bundled("marimba_e4.wav"), semitones);
            for level in [-22.0, -15.0] {
                let recording = scenes::the_sound_alone(&sound, scenes::Room::Measured, level);
                if !recording.speech {
                    continue;
                }
                let only = voice_of(&recording.samples, &sound, OwnSoundPlace::Dictation)
                    .is_some_and(|of_sound| recording.only_own_sound(of_sound));
                if !only {
                    said.push((semitones, level));
                }
            }
        }
        assert!(said.is_empty(), "taken for a dictation: {said:?}");
    }

    /// DanyWhere: the other side for an ordinary dictation: a made-up word
    /// before, with and after the start sound in the measured room, at −25
    /// and −15 dBFS beside the sound at −21 to −9 dBFS, is never only the
    /// sound at the strict place, so it is transcribed.
    #[test]
    fn a_word_beside_the_start_sound_in_an_ordinary_dictation_stays_said() {
        let sound = scenes::bundled("marimba_e4.wav");
        let mut lost = Vec::new();
        for (name, word) in scenes::made_up_words() {
            for word_level in [-25.0, -15.0] {
                let word = scenes::at_level(&word, word_level);
                for onset_ms in [-150isize, 0, 150, 300] {
                    let at = (scenes::SOUND_AT as isize + onset_ms * RATE as isize / 1000) as usize;
                    let mut alone = scenes::room(scenes::KEY_AT, -70.0);
                    scenes::add(&mut alone, &word, at);
                    if scenes::recorded(&alone, scenes::KEY_AT).heard_before_instruction()
                        != HeardBefore::Speech
                    {
                        continue;
                    }
                    for sound_level in [-21.0, -15.0, -9.0] {
                        let mut heard = alone.clone();
                        scenes::add(
                            &mut heard,
                            &scenes::heard_in(
                                &sound,
                                scenes::Room::Measured,
                                sound_level,
                                scenes::KEY_AT,
                            ),
                            0,
                        );
                        let recording = scenes::recorded(&heard, scenes::KEY_AT);
                        let only = voice_of(&recording.samples, &sound, OwnSoundPlace::Dictation)
                            .is_some_and(|of_sound| recording.only_own_sound(of_sound));
                        if only {
                            lost.push(format!("{name} {word_level} {onset_ms} {sound_level}"));
                        }
                    }
                }
            }
        }
        assert!(lost.is_empty(), "lost: {lost:?}");
    }

    /// The same for the instruction's sound after its key, nothing said:
    /// no instruction.
    #[test]
    fn the_instruction_sound_from_the_loudspeaker_is_no_instruction() {
        let mut taken_for_speech = Vec::new();
        for file in ["marimba_b4.wav", "pop_b4.wav"] {
            for level in LEVELS {
                let (recording, sound) = the_sound_alone(file, level);
                if recording.speech_beside_own_sound(voice_of(
                    &recording.samples,
                    &sound,
                    OwnSoundPlace::Instruction,
                )) {
                    taken_for_speech.push((file, level));
                }
            }
        }
        assert!(
            taken_for_speech.is_empty(),
            "taken for an instruction: {taken_for_speech:?}"
        );
    }

    /// The person's own sound file (`sounds.toml`), at another pitch: found
    /// as it is played.
    #[test]
    fn a_sound_at_another_pitch_is_found_as_it_plays() {
        for semitones in [-5.0, 3.0] {
            let sound = at_pitch(&bundled("marimba_e4.wav"), semitones);
            let mut heard = room(81 * FRAME);
            mix(&mut heard, &sound, 3_680, -20.0);
            let recording = recorded(&heard);
            let heard = recording.heard_beside_own_sound(voice_of(
                &recording.samples,
                &sound,
                OwnSoundPlace::Instruction,
            ));
            assert!(!heard.is_transcribed(), "{semitones}: {heard:?}");
        }
    }

    /// Nothing to look for where the sound is silence or the section
    /// empty, and nothing found in a room's noise alone.
    #[test]
    fn nothing_is_looked_for_without_a_sound_or_found_in_noise() {
        assert_eq!(
            voice_of(&room(8_000), &[0.0; 100], OwnSoundPlace::Instruction),
            None
        );
        assert_eq!(
            voice_of(&[], &bundled("pop_e4.wav"), OwnSoundPlace::Instruction),
            None
        );
        assert_eq!(
            voice_of(
                &room(60 * RATE),
                &bundled("pop_e4.wav"),
                OwnSoundPlace::Instruction
            ),
            None
        );
    }

    /// In a long dictation only its start is looked at: the start sound
    /// alone in its first second, then a minute of a room, gives what its
    /// start alone gives, and a voice after the place the sound and its
    /// echo can reach changes nothing.
    #[test]
    fn a_long_dictation_is_looked_at_where_the_sound_can_be() {
        let sound = bundled("marimba_e4.wav");
        let mut heard = room(60 * RATE);
        mix(&mut heard, &sound, 3_680, -20.0);
        let looked_at = SEARCH + sound.len() + AFTER;
        let of_sound = voice_of(&heard, &sound, OwnSoundPlace::Instruction);
        assert!(of_sound.is_some_and(|ms| ms > 0), "{of_sound:?}");
        assert_eq!(
            voice_of(&heard[..looked_at], &sound, OwnSoundPlace::Instruction),
            of_sound
        );
        let voice = sung(400);
        for at in [looked_at, looked_at + RATE, 30 * RATE] {
            let mut with_voice = heard.clone();
            mix(&mut with_voice, &voice, at, -20.0);
            assert_eq!(
                voice_of(&with_voice, &sound, OwnSoundPlace::Instruction),
                of_sound,
                "a voice at {at}"
            );
        }
    }

    /// The sound accounts for no more than its length and its echo.
    #[test]
    fn the_sound_accounts_for_no_more_than_itself_and_its_echo() {
        for file in ["marimba_e4.wav", "marimba_b3.wav", "pop_e4.wav"] {
            let sound = bundled(file);
            for level in LEVELS {
                let (recording, _) = the_sound_alone(file, level);
                if let Some(ms) = voice_of(&recording.samples, &sound, OwnSoundPlace::Instruction) {
                    assert!(
                        ms <= (sound.len() + AFTER) * 1000 / RATE,
                        "{file} {level}: {ms}"
                    );
                }
            }
        }
    }

    /// The length read from a sound's header is the decoded one's, at
    /// its pitch, or up to 3 ms longer (rounded up; the resampler's end).
    #[test]
    fn a_sounds_length_is_read_from_its_header() {
        for file in ["marimba_e4.wav", "pop_b4.wav"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../resources")
                .join(file);
            for semitones in [0.0, 5.0, -3.0] {
                let decoded = played(&path, semitones).expect("the sound").len() * 1000 / RATE;
                let read = length_ms(&path, semitones).expect("its length");
                // Never shorter, so the sound is looked for wherever the
                // decoded one could account for the voice.
                assert!(
                    (decoded..=decoded + 3).contains(&read),
                    "{file} {semitones}: {read} {decoded}"
                );
            }
        }
        assert_eq!(length_ms(Path::new("/nowhere/sound.wav"), 0.0), None);
    }

    /// A rising tone the detector takes for a voice, as a sung "ja" (no
    /// recording of a person is part of the repository; the probe
    /// `examples/start_sound_probe.rs` measures recorded words): where the
    /// start sound isn't heard (headphones), or under it, its voice stays.
    #[test]
    fn a_voice_beside_the_start_sound_stays() {
        let sound = bundled("marimba_e4.wav");
        let voice = sung(400);
        let mut alone = room(81 * FRAME);
        mix(&mut alone, &voice, 4_000, -20.0);
        let recording = recorded(&alone);
        assert_eq!(
            recording.heard_before_instruction(),
            HeardBefore::Speech,
            "the detector hears the made-up voice"
        );
        assert_eq!(
            voice_of(&recording.samples, &sound, OwnSoundPlace::Instruction),
            None,
            "headphones: the sound isn't heard"
        );
        for level in [-30.0, -20.0] {
            let mut both = room(81 * FRAME);
            mix(&mut both, &sound, 3_680, level);
            mix(&mut both, &voice, 4_000, -20.0);
            let recording = recorded(&both);
            assert_eq!(
                recording.heard_beside_own_sound(voice_of(
                    &recording.samples,
                    &sound,
                    OwnSoundPlace::Instruction
                )),
                HeardBefore::Speech,
                "into the sound at {level}"
            );
        }
    }

    /// `ms` of a voiced vowel: pulses at a gliding pitch through two
    /// formants, as a voice is made.
    fn sung(ms: usize) -> Vec<f32> {
        let len = ms * RATE / 1000;
        let mut phase = 0f32;
        let source: Vec<f32> = (0..len)
            .map(|i| {
                let pitch = 110.0 + 60.0 * i as f32 / len as f32;
                phase += pitch / RATE as f32;
                if phase >= 1.0 {
                    phase -= 1.0;
                    1.0
                } else {
                    0.0
                }
            })
            .collect();
        let resonate = |input: &[f32], hz: f32, width: f32| {
            let r = (-std::f32::consts::PI * width / RATE as f32).exp();
            let c = 2.0 * r * (2.0 * std::f32::consts::PI * hz / RATE as f32).cos();
            let (mut y1, mut y2) = (0f32, 0f32);
            input
                .iter()
                .map(|x| {
                    let y = x + c * y1 - r * r * y2;
                    y2 = y1;
                    y1 = y;
                    y
                })
                .collect::<Vec<f32>>()
        };
        let first = resonate(&source, 750.0, 90.0);
        let second = resonate(&source, 1_250.0, 110.0);
        let third = resonate(&source, 2_600.0, 160.0);
        (0..len)
            .map(|i| {
                let envelope = (std::f32::consts::PI * i as f32 / len as f32).sin();
                (first[i] + 0.6 * second[i] + 0.2 * third[i]) * envelope
            })
            .collect()
    }
}
