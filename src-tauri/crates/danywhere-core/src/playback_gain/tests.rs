use super::*;

const RATE: u32 = 16_000;

fn db(factor: f32) -> f32 {
    20.0 * factor.log10()
}

fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |p, s| p.max(s.abs()))
}

/// Something that sounds like a voice to a level meter: a few harmonics of
/// a gliding fundamental, in syllables five times a second, with an RMS of
/// `level` dBFS over its whole length.
fn speech_like(seconds: f32, level: f32) -> Vec<f32> {
    let n = (seconds * RATE as f32) as usize;
    let raw: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let f0 = 140.0 + 20.0 * (2.0 * std::f32::consts::PI * 0.7 * t).sin();
            let phase = 2.0 * std::f32::consts::PI * f0 * t;
            let carrier = phase.sin() + 0.5 * (2.0 * phase).sin() + 0.25 * (3.0 * phase).sin();
            let syllable = (std::f32::consts::PI * 5.0 * t).sin().abs();
            carrier * (0.15 + 0.85 * syllable)
        })
        .collect();
    let scale = from_db(level) / rms(&raw);
    raw.into_iter().map(|s| s * scale).collect()
}

/// White noise with an RMS of `level` dBFS, the same on every run.
fn noise(seconds: f32, level: f32) -> Vec<f32> {
    let n = (seconds * RATE as f32) as usize;
    let mut state: u32 = 0x1234_5678;
    let raw: Vec<f32> = (0..n)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        })
        .collect();
    let scale = from_db(level) / rms(&raw);
    raw.into_iter().map(|s| s * scale).collect()
}

/// Two seconds of speech at −40 dBFS in ten seconds, the rest `rest`.
fn mostly_silent(rest: Vec<f32>) -> Vec<f32> {
    let mut samples = rest;
    let speech = speech_like(2.0, -40.0);
    let at = 4 * RATE as usize;
    for (i, s) in speech.into_iter().enumerate() {
        samples[at + i] = s;
    }
    samples
}

fn with_click(mut samples: Vec<f32>) -> Vec<f32> {
    let middle = samples.len() / 2;
    samples[middle] = 0.99;
    samples
}

fn played(samples: &[f32]) -> Vec<f32> {
    let mut out = samples.to_vec();
    apply(&mut out, gain(samples, RATE));
    out
}

/// Every made-up recording the issue names.
fn recordings() -> Vec<(&'static str, Vec<f32>)> {
    vec![
        ("speech -40 dBFS", speech_like(10.0, -40.0)),
        ("speech -30 dBFS", speech_like(10.0, -30.0)),
        ("speech -20 dBFS", speech_like(10.0, -20.0)),
        ("speech -10 dBFS", speech_like(10.0, -10.0)),
        ("80 % silence", mostly_silent(vec![0.0; 10 * RATE as usize])),
        ("80 % noise -70", mostly_silent(noise(10.0, -70.0))),
        ("one loud click", with_click(speech_like(10.0, -40.0))),
        ("noise -60 dBFS", noise(10.0, -60.0)),
        ("silence", vec![0.0; 10 * RATE as usize]),
        ("zero samples", Vec::new()),
        ("one sample", vec![0.01]),
    ]
}

#[test]
fn measures_speech_at_its_level() {
    for level in [-40.0, -30.0, -20.0] {
        let measured = speech_loudness_dbfs(&speech_like(10.0, level), RATE)
            .unwrap_or_else(|| panic!("speech at {level} dBFS measured"));
        assert!(
            (measured - level).abs() <= 1.5,
            "speech at {level} dBFS measured at {measured}"
        );
    }
}

#[test]
fn raises_quiet_speech_to_the_target() {
    for level in [-40.0, -30.0] {
        let samples = speech_like(10.0, level);
        let after = speech_loudness_dbfs(&played(&samples), RATE).unwrap();
        assert!(
            (after - TARGET_DBFS).abs() <= 0.5,
            "speech at {level} dBFS plays at {after}"
        );
    }
}

#[test]
fn speech_at_the_target_and_above_plays_sample_for_sample() {
    for level in [-20.0, -19.0, -10.0, -20.5] {
        let samples = speech_like(10.0, level);
        assert_eq!(gain(&samples, RATE), 1.0, "speech at {level} dBFS");
        assert_eq!(played(&samples), samples, "speech at {level} dBFS");
    }
}

#[test]
fn a_slightly_quiet_recording_is_raised() {
    let samples = speech_like(10.0, -22.0);
    let raised = db(gain(&samples, RATE));
    assert!((raised - 2.0).abs() <= 0.5, "raised by {raised} dB");
}

#[test]
fn a_long_silence_does_not_drive_the_factor_up() {
    let speech_alone = db(gain(&speech_like(2.0, -40.0), RATE));
    for (name, samples) in [
        (
            "digital silence",
            mostly_silent(vec![0.0; 10 * RATE as usize]),
        ),
        ("noise at -70 dBFS", mostly_silent(noise(10.0, -70.0))),
    ] {
        let raised = db(gain(&samples, RATE));
        assert!(
            (raised - speech_alone).abs() <= 0.5,
            "{name}: raised by {raised} dB, the speech alone by {speech_alone} dB"
        );
    }
}

#[test]
fn noise_and_silence_are_not_raised() {
    for (name, samples) in [
        ("noise at -60 dBFS", noise(10.0, -60.0)),
        ("noise at -56 dBFS", noise(10.0, -56.0)),
        ("silence", vec![0.0; 10 * RATE as usize]),
        ("zero samples", Vec::new()),
        ("one sample", vec![0.01]),
        ("less than a window", speech_like(0.05, -40.0)),
    ] {
        assert_eq!(gain(&samples, RATE), 1.0, "{name}");
        assert_eq!(played(&samples), samples, "{name}");
    }
}

#[test]
fn never_raises_by_more_than_the_limit() {
    let samples = speech_like(10.0, -54.0);
    let raised = db(gain(&samples, RATE));
    assert!(
        (raised - MAX_GAIN_DB).abs() <= 0.01,
        "raised by {raised} dB"
    );
}

#[test]
fn a_peak_is_never_raised_past_the_ceiling() {
    let ceiling = from_db(PEAK_CEILING_DBFS);
    // A click in quiet speech holds the factor back to the click's room.
    let clicked = with_click(speech_like(10.0, -40.0));
    assert_eq!(gain(&clicked, RATE), 1.0);
    // A peak below the ceiling leaves room up to it, and no more.
    let mut samples = speech_like(10.0, -40.0);
    samples[1000] = 0.2;
    let factor = gain(&samples, RATE);
    assert!(factor > 1.0 && 0.2 * factor <= ceiling + 1e-6, "{factor}");
    assert!((0.2 * factor - ceiling).abs() <= 1e-4, "{factor}");
}

#[test]
fn samples_that_are_not_numbers_play_as_they_are() {
    let mut samples = speech_like(10.0, -40.0);
    samples[5] = f32::NAN;
    assert_eq!(gain(&samples, RATE), 1.0);
    samples[5] = f32::INFINITY;
    assert_eq!(gain(&samples, RATE), 1.0);
}

#[test]
fn applying_one_changes_nothing_and_applying_a_factor_multiplies() {
    let samples = speech_like(1.0, -40.0);
    let mut same = samples.clone();
    apply(&mut same, 1.0);
    assert_eq!(same, samples);
    let mut louder = samples.clone();
    apply(&mut louder, 4.0);
    assert!(louder.iter().zip(&samples).all(|(l, s)| *l == s * 4.0));
}

/// The table of the issue: the loudness of each recording before and after,
/// and its peak after, which never passes the ceiling
/// (`cargo test -p danywhere-core playback_gain -- --nocapture`).
#[test]
fn no_recording_clips() {
    let ceiling = from_db(PEAK_CEILING_DBFS);
    println!(
        "| recording | speech before (dBFS) | RMS before | gain (dB) | speech after | RMS after | peak after |"
    );
    for (name, samples) in recordings() {
        let factor = gain(&samples, RATE);
        let after = played(&samples);
        let show = |v: Option<f32>| v.map_or("-".to_string(), |v| format!("{v:.1}"));
        let level = |s: &[f32]| (!s.is_empty() && rms(s) > 0.0).then(|| db(rms(s)));
        println!(
            "| {name} | {} | {} | {:.1} | {} | {} | {} |",
            show(speech_loudness_dbfs(&samples, RATE)),
            show(level(&samples)),
            db(factor),
            show(speech_loudness_dbfs(&after, RATE)),
            show(level(&after)),
            show((peak(&after) > 0.0).then(|| db(peak(&after)))),
        );
        assert!(factor >= 1.0, "{name}: never quieter");
        if factor > 1.0 {
            assert!(peak(&after) <= ceiling + 1e-6, "{name} clips");
        } else {
            assert_eq!(after, samples, "{name}");
        }
        assert!(peak(&after) <= 1.0, "{name} clips");
    }
}
