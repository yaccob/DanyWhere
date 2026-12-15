//! How loud History's player plays a recording: a quiet one is raised to a
//! normal loudness, one at a normal loudness plays sample for sample. The
//! recording itself stays as it was recorded; the factor is applied to the
//! copy the player gets (`danywhere-storage`'s `recording::write_playback_wav`).
//!
//! The loudness is measured over the parts that hold speech, gated as
//! EBU R 128 gates its blocks, so that a long pause doesn't drive the
//! factor up: the recording in windows of 100 ms, the windows quieter than
//! `SPEECH_GATE_DBFS` left out, then those more than `RELATIVE_GATE_DB`
//! below the mean power of the rest; the mean power of what is left is the
//! speech's loudness.

/// Where speech is raised to, as the RMS of its windows: about what a
/// microphone at a sensible level gives for normal speech, and the level
/// most people's other audio plays at.
pub const TARGET_DBFS: f32 = -20.0;

/// The most a recording is raised. Speech at −50 dBFS reaches the target,
/// a quarter of a microphone's level at −40 dBFS has 20 dB of room left;
/// more would mostly raise the room's noise.
pub const MAX_GAIN_DB: f32 = 30.0;

/// No sample is raised past this, so the WAV's 16 bits never clip and the
/// player's resampling has a little room.
pub const PEAK_CEILING_DBFS: f32 = -1.0;

/// A window quieter than this holds no speech to raise: a recording whose
/// windows are all below it (silence, a quiet room) plays as it is, so its
/// noise isn't raised to a roar.
pub const SPEECH_GATE_DBFS: f32 = -55.0;

/// The windows this far below the mean power of the windows past the
/// absolute gate are pauses between words, and left out (EBU R 128's
/// relative gate).
pub const RELATIVE_GATE_DB: f32 = 10.0;

/// A raise smaller than this isn't made: it would hardly be heard, and a
/// recording near the target plays sample for sample.
pub const SMALLEST_RAISE_DB: f32 = 1.0;

/// The length of a window, in seconds.
const WINDOW_SECONDS: f32 = 0.1;

fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// The mean power of each whole window; a rest shorter than a window is
/// left out.
fn window_powers(samples: &[f32], sample_rate: u32) -> Vec<f64> {
    let len = ((sample_rate as f32 * WINDOW_SECONDS) as usize).max(1);
    samples
        .chunks_exact(len)
        .map(|w| w.iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>() / len as f64)
        .collect()
}

fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

/// The loudness of the parts of `samples` that hold speech, in dBFS, or
/// `None` where no window holds any (silence, a quiet room, less than a
/// window, samples that aren't numbers).
pub fn speech_loudness_dbfs(samples: &[f32], sample_rate: u32) -> Option<f32> {
    if samples.iter().any(|s| !s.is_finite()) {
        return None;
    }
    let gate = f64::from(from_db(SPEECH_GATE_DBFS)).powi(2);
    let loud: Vec<f64> = window_powers(samples, sample_rate)
        .into_iter()
        .filter(|p| *p >= gate)
        .collect();
    let relative = mean(&loud)? * f64::from(from_db(-RELATIVE_GATE_DB)).powi(2);
    let speech: Vec<f64> = loud.into_iter().filter(|p| *p >= relative).collect();
    mean(&speech).map(|p| (10.0 * p.log10()) as f32)
}

/// The factor History's player multiplies `samples` with: raises the
/// speech to `TARGET_DBFS`, by `MAX_GAIN_DB` at most, no peak past
/// `PEAK_CEILING_DBFS`; never below 1, and exactly 1 where it would raise
/// by less than `SMALLEST_RAISE_DB` or nothing can be measured.
pub fn gain(samples: &[f32], sample_rate: u32) -> f32 {
    let Some(loudness) = speech_loudness_dbfs(samples, sample_rate) else {
        return 1.0;
    };
    let wanted_db = (TARGET_DBFS - loudness).min(MAX_GAIN_DB);
    let peak = samples.iter().fold(0f32, |p, s| p.max(s.abs()));
    let factor = from_db(wanted_db).min(from_db(PEAK_CEILING_DBFS) / peak);
    if factor < from_db(SMALLEST_RAISE_DB) {
        1.0
    } else {
        factor
    }
}

/// Multiply `samples` with `factor`; 1 leaves them as they are.
pub fn apply(samples: &mut [f32], factor: f32) {
    if factor == 1.0 {
        return;
    }
    for s in samples {
        *s *= factor;
    }
}

#[cfg(test)]
mod tests;
