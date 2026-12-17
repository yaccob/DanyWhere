//! The start sound as a microphone beside the loudspeaker hears it in a
//! room, made up for the tests and the measurements: the sound, its echo
//! in the band of its fundamental, a room's noise, and words said beside
//! it. Measured on a MacBook Pro (2026-12-17): what today's fit leaves of
//! the sound is the room's echo, 16 to 18 dB below the sound's loudest
//! frame, almost wholly in the band of its fundamental, and it falls with
//! the fit's length (16 ms: −30.8 dBFS, 100 ms: −33.8, 200 ms: −36.9).

use std::path::Path;
use std::sync::{mpsc, Arc};

use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;

use super::{taken_out, voice_by, Rule, RATE, TAPS_AFTER};
use crate::audio_toolkit::audio::{CaptureSink, CaptureVad};
use crate::audio_toolkit::decode_audio_file;
use danywhere_core::decode_policy::VadPolicy;
use danywhere_core::dictation_flow::ports::Recording;
use handy_recorder::{AudioChunk, Sink};

pub const FRAME: usize = 256;

/// Where the start sound arrives after the recording's first audio
/// (measured: 211 to 246 ms), and where the instruction's key cuts.
pub const SOUND_AT: usize = 230 * RATE / 1000;
pub const KEY_AT: usize = 1_300 * RATE / 1000;

pub fn bundled(file: &str) -> Vec<f32> {
    decode_audio_file(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../resources")
            .join(file),
    )
    .expect("the bundled sound")
}

/// Numbers from 0 to 1, the same on every run for a `seed`.
fn noise(seed: u32) -> impl FnMut() -> f32 {
    let mut state = seed;
    move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1 << 24) as f32
    }
}

/// A room's noise, pinkish, `rms_db` dBFS.
pub fn room(len: usize, rms_db: f32) -> Vec<f32> {
    let mut white = noise(0x1357_9bdf);
    let (mut a, mut b, mut c) = (0f32, 0f32, 0f32);
    let out: Vec<f32> = (0..len)
        .map(|_| {
            let w = white() - 0.5;
            a = 0.997 * a + 0.03 * w;
            b = 0.96 * b + 0.15 * w;
            c = 0.5 * c + 0.5 * w;
            a + b + c
        })
        .collect();
    let rms = (out.iter().map(|x| x * x).sum::<f32>() / len.max(1) as f32).sqrt();
    let gain = 10f32.powf(rms_db / 20.0) / rms.max(1e-12);
    out.into_iter().map(|x| x * gain).collect()
}

/// The level of the loudest frame of `samples`, in dBFS.
pub fn loudest_db(samples: &[f32]) -> f32 {
    let loudest = samples
        .chunks(FRAME)
        .map(|f| f.iter().map(|s| s * s).sum::<f32>() / FRAME as f32)
        .fold(0f32, f32::max);
    10.0 * loudest.max(1e-15).log10()
}

/// `what` scaled so that its loudest frame lies at `level` dBFS.
pub fn at_level(what: &[f32], level: f32) -> Vec<f32> {
    let gain = 10f32.powf((level - loudest_db(what)) / 20.0);
    what.iter().map(|s| s * gain).collect()
}

/// `what` added to `into` from `at` on.
pub fn add(into: &mut [f32], what: &[f32], at: usize) {
    for (slot, sample) in into.iter_mut().skip(at).zip(what) {
        *slot += sample;
    }
}

/// The frequency `sound` is loudest at: its fundamental, for our bars.
fn fundamental_hz(sound: &[f32]) -> f32 {
    let spectrum = spectrum_of(sound, sound.len().next_power_of_two());
    let n = spectrum.len();
    let loudest = (1..n / 2)
        .max_by(|a, b| spectrum[*a].norm_sqr().total_cmp(&spectrum[*b].norm_sqr()))
        .unwrap_or(1);
    loudest as f32 * RATE as f32 / n as f32
}

fn spectrum_of(signal: &[f32], n: usize) -> Vec<Complex32> {
    let mut buffer = vec![Complex32::new(0.0, 0.0); n];
    for (slot, sample) in buffer.iter_mut().zip(signal) {
        slot.re = *sample;
    }
    FftPlanner::new().plan_fft_forward(n).process(&mut buffer);
    buffer
}

fn convolved(a: &[f32], b: &[f32]) -> Vec<f32> {
    let len = a.len() + b.len() - 1;
    let n = len.next_power_of_two();
    let x = spectrum_of(a, n);
    let y = spectrum_of(b, n);
    let mut product: Vec<Complex32> = x.iter().zip(&y).map(|(p, q)| p * q).collect();
    FftPlanner::new().plan_fft_inverse(n).process(&mut product);
    product[..len].iter().map(|c| c.re / n as f32).collect()
}

/// A room's echo of `sound` in the band of its fundamental: decaying noise
/// (−60 dB over `rt60_ms`) from 2 ms on, through a resonance at the
/// sound's loudest frequency, of unit energy.
fn echo_of(sound: &[f32], rt60_ms: usize) -> Vec<f32> {
    let hz = fundamental_hz(sound);
    let len = rt60_ms * RATE / 1000;
    let start = 2 * RATE / 1000;
    let mut white = noise(0x2468_ace1 ^ rt60_ms as u32);
    let tail: Vec<f32> = (0..start + len)
        .map(|i| {
            let w = white() - 0.5;
            if i < start {
                0.0
            } else {
                w * 10f32.powf(-3.0 * (i - start) as f32 / len as f32)
            }
        })
        .collect();
    // A resonance 60 Hz wide at the fundamental.
    let r = (-std::f32::consts::PI * 60.0 / RATE as f32).exp();
    let c = 2.0 * r * (2.0 * std::f32::consts::PI * hz / RATE as f32).cos();
    let (mut y1, mut y2) = (0f32, 0f32);
    let ringing: Vec<f32> = tail
        .iter()
        .map(|x| {
            let y = x + c * y1 - r * r * y2;
            y2 = y1;
            y1 = y;
            y
        })
        .collect();
    let energy = ringing.iter().map(|x| x * x).sum::<f32>().sqrt();
    let response: Vec<f32> = ringing.iter().map(|x| x / energy.max(1e-12)).collect();
    convolved(sound, &response)
}

/// How far below the sound's loudest frame today's fit leaves the loudest
/// frame of what it doesn't explain, in dB.
fn rest_below_db(heard: &[f32], sound: &[f32]) -> f32 {
    loudest_db(heard) - loudest_db(&taken_out(heard, sound, TAPS_AFTER).rest)
}

/// `sound` as the microphone hears it from the loudspeaker in a room
/// whose echo lasts `rt60_ms`: the direct sound and its echo in the band
/// of its fundamental, as loud as leaves the loudest frame of today's
/// rest `rest_db` below the loudest frame of the whole, which lies at
/// `level` dBFS. The silence before the sound is part of it, as in a
/// recording: it begins `SOUND_AT` after the recording.
pub fn in_room(sound: &[f32], rt60_ms: usize, rest_db: f32, level: f32) -> Vec<f32> {
    let echo = echo_of(sound, rt60_ms);
    let heard = |gain: f32| {
        let mut heard = vec![0f32; SOUND_AT + echo.len()];
        add(&mut heard, sound, SOUND_AT);
        add(
            &mut heard,
            &echo.iter().map(|e| e * gain).collect::<Vec<_>>(),
            SOUND_AT,
        );
        heard
    };
    // The rest grows with the echo's gain alone: find it twice over.
    let mut gain = 0.1f32;
    for _ in 0..3 {
        let below = rest_below_db(&heard(gain), sound);
        gain *= 10f32.powf((below - rest_db) / 20.0);
    }
    at_level(&heard(gain), level)
}

/// `heard` through a recording's sink and detector, cut where `key_at`
/// lies as a spoken instruction's key cuts it: the text section.
pub fn recorded(heard: &[f32], key_at: usize) -> Recording {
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
    for frame in heard[..key_at.min(heard.len())].as_chunks::<FRAME>().0 {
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

/// A room the start sound is heard in.
#[derive(Clone, Copy, Debug)]
pub enum Room {
    /// An echo in the band of the sound's fundamental lasting `echo_ms`,
    /// as loud as leaves today's rest 17 dB below the sound.
    Fundamental { echo_ms: usize },
    /// The room of a real recording (measured on 2026-12-17 with the code
    /// of the first rule, never released): 240 echoes of the sound, evenly from 4 to 350 ms after
    /// it, each of strength 0.06 · exp(−t / 0.15 s) and a random sign,
    /// and a quiet noise (standard deviation 12 of 32768). `marimba_e4`
    /// in it at −15 dBFS: explained share 0.955 (real 0.949), rest −31.6
    /// dBFS (real −30.8), 688 ms of voice for the detector, all left.
    Measured,
}

/// `sound` as heard in `room`, its loudest frame at `level` dBFS,
/// beginning `SOUND_AT` after the recording, over the room's noise.
pub fn heard_in(sound: &[f32], room_kind: Room, level: f32, len: usize) -> Vec<f32> {
    match room_kind {
        Room::Fundamental { echo_ms } => {
            let mut heard = room(len, -70.0);
            add(&mut heard, &in_room(sound, echo_ms, 17.0, level), 0);
            heard
        }
        Room::Measured => {
            let direct = at_level(sound, level);
            let mut heard = vec![0f32; len.max(SOUND_AT + direct.len())];
            add(&mut heard, &direct, SOUND_AT);
            let mut random = noise(0x0bad_cafe);
            for i in 0..240 {
                let t = 0.004 + (0.350 - 0.004) * i as f32 / 239.0;
                let sign = if random() < 0.5 { -1.0 } else { 1.0 };
                let strength = sign * 0.06 * (-t / 0.15).exp();
                let at = SOUND_AT + (t * RATE as f32) as usize;
                let echo: Vec<f32> = direct.iter().map(|s| s * strength).collect();
                add(&mut heard, &echo, at);
            }
            let deviation = 12.0 / 32_768.0;
            for slot in heard.iter_mut() {
                // Uniform noise with this standard deviation.
                *slot += (random() - 0.5) * deviation * 12f32.sqrt();
            }
            heard.truncate(len);
            heard
        }
    }
}

/// A section before the key with only `sound` in it, heard in `room`.
pub fn the_sound_alone(sound: &[f32], room_kind: Room, level: f32) -> Recording {
    recorded(&heard_in(sound, room_kind, level, KEY_AT), KEY_AT)
}

/// `samples` `gain_db` louder: another microphone's gain.
pub fn louder(samples: &[f32], gain_db: f32) -> Vec<f32> {
    let gain = 10f32.powf(gain_db / 20.0);
    samples.iter().map(|s| s * gain).collect()
}

/// `ms` of a voiced vowel at a pitch gliding from `from_hz` by half of
/// it, through the formants `formants` (Hz): pulses through resonances,
/// as a voice is made. No recording of a person is part of the
/// repository.
pub fn voiced(ms: usize, from_hz: f32, formants: [f32; 3]) -> Vec<f32> {
    let len = ms * RATE / 1000;
    let mut phase = 0f32;
    let source: Vec<f32> = (0..len)
        .map(|i| {
            phase += (from_hz + 0.5 * from_hz * i as f32 / len as f32) / RATE as f32;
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
    let first = resonate(&source, formants[0], 90.0);
    let second = resonate(&source, formants[1], 110.0);
    let third = resonate(&source, formants[2], 160.0);
    (0..len)
        .map(|i| {
            let envelope = (std::f32::consts::PI * i as f32 / len as f32).sin();
            (first[i] + 0.6 * second[i] + 0.2 * third[i]) * envelope
        })
        .collect()
}

/// Made-up short words: a low and a high voice, "a", "e" and "o", short
/// and longer.
pub fn made_up_words() -> Vec<(String, Vec<f32>)> {
    let vowels = [
        ("a", [750.0, 1_250.0, 2_600.0]),
        ("e", [450.0, 1_900.0, 2_600.0]),
        ("o", [480.0, 900.0, 2_500.0]),
    ];
    let mut words = Vec::new();
    for (voice, hz) in [("low", 105.0), ("high", 205.0)] {
        for (vowel, formants) in vowels {
            for ms in [250, 450] {
                words.push((format!("{voice}-{vowel}-{ms}"), voiced(ms, hz, formants)));
            }
        }
    }
    words
}

/// Whether the dictation takes the section before an instruction's key
/// for said by `rule`, as `ports::own_sound_voice` and
/// `Recording::heard_beside_own_sound` do.
pub fn said(recording: &Recording, sound: &[f32], rule: Rule) -> bool {
    let sound_ms = sound.len() * 1000 / RATE;
    let of_sound = if recording.could_be_only_own_sound(sound_ms) {
        voice_by(&recording.samples, sound, rule)
    } else {
        None
    };
    recording.heard_beside_own_sound(of_sound).is_transcribed()
}
