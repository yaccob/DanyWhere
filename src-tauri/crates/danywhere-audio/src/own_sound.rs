//! DanyWhere: the app's own feedback sound in a recording. The start sound
//! plays once the microphone sends its first audio, and the instruction
//! sound right after an instruction's key, both from the computer's own
//! loudspeaker: the microphone hears them, and Earshot takes a marimba
//! stroke for a voice for up to a second (measured 2026-12-17). So a
//! pause with only the sound in it would count as said.
//!
//! [`voice_without`] finds the sound as it was played (the file, at its
//! pitch) in a section's samples, wherever it arrived, fits it with a short
//! filter (the loudspeaker's and the microphone's colour, the room's first
//! reflections, the volume), takes it out and judges what is left with the
//! recording's own sink and detector: the voice that is left is the
//! person's. It is used for that decision only, and only beside a spoken
//! instruction's key (the section before it and the instruction's own);
//! the recording stays as it is, in History too.
//!
//! What it can cost: a single short word that falls wholly into the sound
//! may count as a pause right before an instruction, since the detector no
//! longer hears it once the sound is out (14 to 24 % of such mixtures of
//! real speech with the start sound; never in 891 real dictations and 94
//! real instructions, 2026-12-17). Its energy doesn't tell it apart: a
//! real pause's echo, longer than the filter, leaves more than such a word.

use std::path::Path;
use std::sync::{mpsc, Arc};

use rustfft::{num_complex::Complex32, FftPlanner};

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

/// How many milliseconds of the voice the recording's detector hears in
/// `samples` the `sound` accounts for: the voice in them less the voice
/// left once the sound is taken out, both judged alike, so that what the
/// judge itself makes of a section cancels out; never more than the
/// sound's length and [`AFTER`]. `None` where there is nothing to look
/// for, the sound wasn't heard ([`HEARD_SHARE`]: headphones, a muted or
/// quiet loudspeaker) or the detector failed; the detector's word stands
/// then.
pub fn voice_of(samples: &[f32], sound: &[f32]) -> Option<usize> {
    if samples.is_empty() || sound.iter().all(|s| *s == 0.0) {
        return None;
    }
    // Only where the sound can lie: the voice after it is the same with
    // and without it, and a long dictation costs no more than a short one.
    let samples = &samples[..samples.len().min(SEARCH + sound.len() + AFTER)];
    let (rest, share) = taken_out(samples, sound);
    if share < HEARD_SHARE {
        return None;
    }
    let most = (sound.len() + AFTER) * 1000 / RATE;
    Some(
        voice_in(samples)?
            .saturating_sub(voice_in(&rest)?)
            .min(most),
    )
}

/// `samples` with `sound` taken out, and the share of their energy where
/// the sound lies that it explained: placed where it is most alike, and
/// shaped by the short filter that makes it most like `samples` there
/// (the loudspeaker's and the microphone's colour, the room's first
/// reflections, the volume). The filter is short beside the sound, so it
/// can't shape the sound into a word said beside it.
fn taken_out(samples: &[f32], sound: &[f32]) -> (Vec<f32>, f64) {
    let place = best_place(samples, sound);
    let filter = fitted(samples, sound, place);
    let mut rest = samples.to_vec();
    for (tap, weight) in filter.iter().enumerate() {
        let shift = place + tap as isize - TAPS_BEFORE as isize;
        for (j, s) in sound.iter().enumerate() {
            let i = shift + j as isize;
            if let Some(slot) = usize::try_from(i).ok().and_then(|i| rest.get_mut(i)) {
                *slot -= weight * s;
            }
        }
    }
    let from = (place - TAPS_BEFORE as isize).clamp(0, samples.len() as isize) as usize;
    let to =
        (place + (sound.len() + TAPS_AFTER) as isize).clamp(0, samples.len() as isize) as usize;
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
    (rest, share)
}

/// The filter (taps from [`TAPS_BEFORE`] before `place` on) that makes
/// `sound` most like `samples` there, by least squares.
fn fitted(samples: &[f32], sound: &[f32], place: isize) -> Vec<f32> {
    let taps = TAPS_BEFORE + TAPS_AFTER;
    // The sound's autocorrelation: the normal equations' matrix.
    let auto: Vec<f64> = (0..taps)
        .map(|k| {
            sound
                .iter()
                .zip(&sound[k.min(sound.len())..])
                .map(|(a, b)| f64::from(*a) * f64::from(*b))
                .sum()
        })
        .collect();
    let right: Vec<f64> = (0..taps)
        .map(|tap| {
            let shift = place + tap as isize - TAPS_BEFORE as isize;
            sound
                .iter()
                .enumerate()
                .filter_map(|(j, s)| {
                    let i = usize::try_from(shift + j as isize).ok()?;
                    samples.get(i).map(|x| f64::from(*x) * f64::from(*s))
                })
                .sum()
        })
        .collect();
    let ridge = auto[0] * 1e-4 + 1e-12;
    let mut matrix: Vec<Vec<f64>> = (0..taps)
        .map(|row| {
            (0..taps)
                .map(|column| auto[row.abs_diff(column)] + if row == column { ridge } else { 0.0 })
                .collect()
        })
        .collect();
    solve(&mut matrix, right)
        .into_iter()
        .map(|weight| weight as f32)
        .collect()
}

/// Solves `matrix · x = right` for a symmetric positive definite matrix
/// (Gaussian elimination; the ridge keeps it regular).
fn solve(matrix: &mut [Vec<f64>], mut right: Vec<f64>) -> Vec<f64> {
    let n = right.len();
    for pivot in 0..n {
        let diagonal = matrix[pivot][pivot];
        for row in pivot + 1..n {
            let factor = matrix[row][pivot] / diagonal;
            for column in pivot..n {
                matrix[row][column] -= factor * matrix[pivot][column];
            }
            right[row] -= factor * right[pivot];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let known: f64 = (row + 1..n).map(|c| matrix[row][c] * x[c]).sum();
        x[row] = (right[row] - known) / matrix[row][row];
    }
    x
}

/// Where `sound` begins in `samples` (it may have begun before them): the
/// lag of the largest normalized cross-correlation, within [`SEARCH`].
fn best_place(samples: &[f32], sound: &[f32]) -> isize {
    let n = (samples.len() + sound.len()).next_power_of_two();
    let mut planner = FftPlanner::<f32>::new();
    let forward = planner.plan_fft_forward(n);
    let inverse = planner.plan_fft_inverse(n);
    let spectrum = |signal: &[f32]| {
        let mut buffer = vec![Complex32::new(0.0, 0.0); n];
        for (slot, sample) in buffer.iter_mut().zip(signal) {
            slot.re = *sample;
        }
        forward.process(&mut buffer);
        buffer
    };
    let x = spectrum(samples);
    let s = spectrum(sound);
    let mut cross: Vec<Complex32> = x.iter().zip(&s).map(|(a, b)| a * b.conj()).collect();
    inverse.process(&mut cross);
    // The energy of `samples` under the sound at each lag.
    let mut energy = vec![0f64; samples.len() + 1];
    for (i, sample) in samples.iter().enumerate() {
        energy[i + 1] = energy[i] + f64::from(*sample) * f64::from(*sample);
    }
    let score = |lag: isize| {
        let from = lag.clamp(0, samples.len() as isize) as usize;
        let to = (lag + sound.len() as isize).clamp(0, samples.len() as isize) as usize;
        let under = energy[to] - energy[from.min(to)];
        let c = f64::from(cross[lag.rem_euclid(n as isize) as usize].re);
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

    const LEVELS: [f32; 6] = [-35.0, -30.0, -25.0, -20.0, -15.0, -10.0];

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
                let heard = recording.heard_beside_own_sound(voice_of(&recording.samples, &sound));
                if heard.is_transcribed() {
                    taken_for_speech.push((file, level));
                }
            }
        }
        assert!(
            detector_speech >= 6,
            "the detector alone takes the sound for speech: {detector_speech}"
        );
        assert!(
            taken_for_speech.is_empty(),
            "taken for a dictation: {taken_for_speech:?}"
        );
    }

    /// The same for the instruction's sound after its key, nothing said:
    /// no instruction.
    #[test]
    fn the_instruction_sound_from_the_loudspeaker_is_no_instruction() {
        let mut taken_for_speech = Vec::new();
        for file in ["marimba_b4.wav", "pop_b4.wav"] {
            for level in LEVELS {
                let (recording, sound) = the_sound_alone(file, level);
                if recording.speech_beside_own_sound(voice_of(&recording.samples, &sound)) {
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
            let heard = recording.heard_beside_own_sound(voice_of(&recording.samples, &sound));
            assert!(!heard.is_transcribed(), "{semitones}: {heard:?}");
        }
    }

    /// Nothing to look for where the sound is silence or the section
    /// empty, and nothing found in a room's noise alone.
    #[test]
    fn nothing_is_looked_for_without_a_sound_or_found_in_noise() {
        assert_eq!(voice_of(&room(8_000), &[0.0; 100]), None);
        assert_eq!(voice_of(&[], &bundled("pop_e4.wav")), None);
        assert_eq!(voice_of(&room(60 * RATE), &bundled("pop_e4.wav")), None);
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
        let of_sound = voice_of(&heard, &sound);
        assert!(of_sound.is_some_and(|ms| ms > 0), "{of_sound:?}");
        assert_eq!(voice_of(&heard[..looked_at], &sound), of_sound);
        let voice = sung(400);
        for at in [looked_at, looked_at + RATE, 30 * RATE] {
            let mut with_voice = heard.clone();
            mix(&mut with_voice, &voice, at, -20.0);
            assert_eq!(voice_of(&with_voice, &sound), of_sound, "a voice at {at}");
        }
    }

    /// The sound accounts for no more than its length and its echo.
    #[test]
    fn the_sound_accounts_for_no_more_than_itself_and_its_echo() {
        for file in ["marimba_e4.wav", "marimba_b3.wav", "pop_e4.wav"] {
            let sound = bundled(file);
            for level in LEVELS {
                let (recording, _) = the_sound_alone(file, level);
                if let Some(ms) = voice_of(&recording.samples, &sound) {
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
            voice_of(&recording.samples, &sound),
            None,
            "headphones: the sound isn't heard"
        );
        for level in [-30.0, -20.0] {
            let mut both = room(81 * FRAME);
            mix(&mut both, &sound, 3_680, level);
            mix(&mut both, &voice, 4_000, -20.0);
            let recording = recorded(&both);
            assert_eq!(
                recording.heard_beside_own_sound(voice_of(&recording.samples, &sound)),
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
