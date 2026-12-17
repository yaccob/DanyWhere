//! Candidate measures of whether a voice was heard beside the instruction's
//! own sound and a noise, for `instruction_measure.rs` only (2026-12-17):
//! the detector on the section with the fitted sound taken out (`rest`),
//! the detector on what follows the sound's end, and the frames whose
//! spectrum outside the sound's bands is harmonic at a voice's pitch
//! (70 to 400 Hz, a comb over the bins' deviation from their
//! neighbourhood), each at a few thresholds. None was safe enough.

use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;

use super::{bands_of, free_share, taken_out, HEARD_SHARE, LEAST_FREE_SHARE, RATE, TAPS_AFTER};
use danywhere_core::dictation_flow::ports::Recording;

/// The harmonic measure's frames: 64 ms every 8 ms.
const WINDOW: usize = 1024;
const HOP: usize = 128;
/// The comb's scores and the levels (dBFS, outside the sound's bands)
/// a frame needs to count as voiced.
const THETAS: [f32; 3] = [0.25, 0.35, 0.45];
const GATES: [f32; 2] = [-70.0, -60.0];

/// One case's numbers, in the table's order.
pub struct Features {
    /// The detector on the rest (ms) and where the sound ends (ms); the
    /// detector after its end and 300 ms later (ms); then per score and
    /// level the voiced frames and the longest run of them.
    counts: Vec<(usize, usize)>,
}

impl Features {
    /// The numbers as the table's columns.
    pub fn columns(&self) -> String {
        self.counts
            .iter()
            .map(|(all, run)| format!("{all}\t{run}"))
            .collect::<Vec<_>>()
            .join("\t")
    }
}

/// Each frame's comb score (the best over pitches of 70 to 400 Hz) and
/// its level in dBFS over the bins it looks at.
pub fn frames(samples: &[f32], sound: &[f32]) -> Vec<(f32, f32)> {
    let half = WINDOW / 2;
    let hz = RATE as f32 / WINDOW as f32;
    // Which bins count, and which frames are skipped.
    let mut free = vec![true; half + 1];
    let mut skip = 0..0;
    if !sound.is_empty() {
        let taken = taken_out(samples, sound, TAPS_AFTER);
        if taken.share >= HEARD_SHARE {
            let bands = bands_of(sound);
            if free_share(&bands) >= LEAST_FREE_SHARE {
                for (k, slot) in free.iter_mut().enumerate() {
                    *slot = !bands[(k / 2).min(bands.len() - 1)];
                }
            } else {
                let from = taken.place.max(0) as usize;
                skip = from..from + sound.len() + 100 * RATE / 1000;
            }
        }
    }
    let low = (100.0 / hz).ceil() as usize;
    let high = (4_000.0 / hz).floor() as usize;
    let window: Vec<f32> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos())
        .collect();
    let scale = 1.0 / (WINDOW as f32 * window.iter().map(|w| w * w).sum::<f32>());
    let fft = FftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let mut buffer = vec![Complex32::new(0.0, 0.0); WINDOW];
    let lags: Vec<f32> = (40..=228).map(|l| l as f32 / RATE as f32).collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start + WINDOW / 2 < samples.len() {
        let overlaps = start < skip.end && start + WINDOW > skip.start;
        for (i, slot) in buffer.iter_mut().enumerate() {
            let sample = samples.get(start + i).copied().unwrap_or(0.0);
            *slot = Complex32::new(sample * window[i], 0.0);
        }
        fft.process(&mut buffer);
        let power: Vec<f32> = (0..=half)
            .map(|k| buffer[k].norm_sqr() * 2.0 * scale)
            .collect();
        let level: f32 = (low..=high).filter(|k| free[*k]).map(|k| power[k]).sum();
        let level = 10.0 * level.max(1e-15).log10();
        if overlaps {
            out.push((0.0, level));
            start += HOP;
            continue;
        }
        let amp: Vec<f32> = power.iter().map(|p| p.sqrt()).collect();
        let c: Vec<f32> = (0..=half)
            .map(|k| {
                if k < low || k > high || !free[k] {
                    return 0.0;
                }
                let around: Vec<f32> = (k.saturating_sub(4)..=(k + 4).min(half))
                    .filter(|j| *j >= low && *j <= high && free[*j])
                    .map(|j| amp[j])
                    .collect();
                amp[k] - around.iter().sum::<f32>() / around.len() as f32
            })
            .collect();
        let norm: f32 = c.iter().map(|x| x.abs()).sum();
        let best = if norm > 0.0 {
            lags.iter()
                .map(|tau| {
                    (low..=high)
                        .map(|k| c[k] * (2.0 * std::f32::consts::PI * k as f32 * hz * tau).cos())
                        .sum::<f32>()
                        / norm
                })
                .fold(f32::MIN, f32::max)
        } else {
            0.0
        };
        out.push((best, level));
        start += HOP;
    }
    out
}

/// `recording`'s numbers beside `sound` (empty: none was heard).
pub fn features(recording: &Recording, sound: &[f32]) -> Features {
    let samples = &recording.samples;
    let mut counts = Vec::new();
    // The detector on what is left once the fitted sound is out, and on
    // what follows the sound's end (+0, +300 ms).
    let (rest, end) = if sound.is_empty() {
        (samples.clone(), 0)
    } else {
        let taken = taken_out(samples, sound, TAPS_AFTER);
        if taken.share >= HEARD_SHARE {
            (
                taken.rest,
                (taken.place.max(0) as usize + sound.len()).min(samples.len()),
            )
        } else {
            (samples.clone(), 0)
        }
    };
    let voice = |of: &[f32]| super::voice_in(of).unwrap_or(0);
    counts.push((voice(&rest), end * 1000 / RATE));
    let after = |ms: usize| &samples[(end + ms * RATE / 1000).min(samples.len())..];
    counts.push((voice(after(0)), voice(after(300))));
    if std::env::var_os("DANYWHERE_NO_VOICING").is_some() {
        return Features { counts };
    }
    let frames = frames(&recording.samples, sound);
    for theta in THETAS {
        for gate in GATES {
            let mut all = 0;
            let mut run = 0;
            let mut longest = 0;
            for (score, level) in &frames {
                if *score >= theta && *level >= gate {
                    all += 1;
                    run += 1;
                    longest = longest.max(run);
                } else {
                    run = 0;
                }
            }
            counts.push((all, longest));
        }
    }
    Features { counts }
}
