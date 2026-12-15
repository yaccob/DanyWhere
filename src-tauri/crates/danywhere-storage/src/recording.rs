//! The files History keeps: new recordings are Ogg Opus, older ones may
//! still be WAV until they are converted. Everything that reads a recording
//! goes through here, so both formats keep working.

use anyhow::{anyhow, bail, Result};
use danywhere_core::playback_gain;
use std::path::{Path, PathBuf};

pub mod names;
mod opus_file;
mod wav_file;

pub use self::opus_file::{read_opus_samples, save_opus_file};
pub use self::wav_file::{read_wav_samples, save_wav_file, verify_wav_file};

/// Extension of new recordings.
pub const RECORDING_EXTENSION: &str = "opus";

/// File name of a new recording with the given stem (`handy-<time>`).
pub fn recording_file_name(stem: &str) -> String {
    format!("{stem}.{RECORDING_EXTENSION}")
}

fn is_opus(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(RECORDING_EXTENSION))
}

/// Write a new recording.
pub fn save_recording<P: AsRef<Path>>(path: P, samples: &[f32]) -> Result<()> {
    save_opus_file(path, samples)
}

/// Read a recording in either format, as 16 kHz mono samples.
pub fn read_recording_samples<P: AsRef<Path>>(path: P) -> Result<Vec<f32>> {
    let path = path.as_ref();
    if is_opus(path) {
        read_opus_samples(path)
    } else {
        read_wav_samples(path)
    }
}

/// Check a written recording by reading it back.
pub fn verify_recording<P: AsRef<Path>>(path: P, expected_samples: usize) -> Result<()> {
    let actual = read_recording_samples(path)?.len();
    if actual != expected_samples {
        bail!(
            "Recording sample count mismatch: expected {}, got {}",
            expected_samples,
            actual
        );
    }
    Ok(())
}

/// The rate of every recording's samples.
const RECORDING_RATE: u32 = 16_000;

/// A WAV the history player can play, at a loudness one can listen to: a
/// decoded copy in `cache_dir` of an Opus recording, raised where it is
/// quiet (`danywhere_core::playback_gain`); a WAV recording itself, or a
/// raised copy of it where it is quiet. The recording stays as it was.
/// Copies older than a minute are removed on the way: the player reads a
/// copy right after asking.
pub fn write_playback_wav(recording: &Path, cache_dir: &Path) -> Result<PathBuf> {
    if !is_opus(recording) {
        return Ok(match quiet_wav_samples(recording) {
            Ok(Some(samples)) => playback_copy(recording, cache_dir, samples)?,
            Ok(None) => recording.to_path_buf(),
            Err(e) => {
                log::warn!("Playing {recording:?} as it is, its loudness unknown: {e}");
                recording.to_path_buf()
            }
        });
    }
    let mut samples = read_opus_samples(recording)?;
    let factor = playback_gain::gain(&samples, RECORDING_RATE);
    playback_gain::apply(&mut samples, factor);
    playback_copy(recording, cache_dir, samples)
}

/// A WAV recording's samples raised for playback, or `None` where it plays
/// as it is: loud enough, or not in a recording's format (16 kHz mono,
/// 16 bits), whose samples a copy would change.
fn quiet_wav_samples(recording: &Path) -> Result<Option<Vec<f32>>> {
    let spec = hound::WavReader::open(recording)?.spec();
    let recording_format = spec.channels == 1
        && spec.sample_rate == RECORDING_RATE
        && spec.bits_per_sample == 16
        && spec.sample_format == hound::SampleFormat::Int;
    if !recording_format {
        return Ok(None);
    }
    let mut samples = read_wav_samples(recording)?;
    let factor = playback_gain::gain(&samples, RECORDING_RATE);
    if factor == 1.0 {
        return Ok(None);
    }
    playback_gain::apply(&mut samples, factor);
    Ok(Some(samples))
}

/// Write `samples` as the player's copy of `recording` in `cache_dir`.
fn playback_copy(recording: &Path, cache_dir: &Path, samples: Vec<f32>) -> Result<PathBuf> {
    std::fs::create_dir_all(cache_dir)?;
    remove_stale_playback_copies(cache_dir, std::time::Duration::from_secs(60));

    let stem = recording
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("Recording has no file name: {:?}", recording))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let wav = cache_dir.join(format!("{stem}-{nanos}.wav"));
    save_wav_file(&wav, &samples)?;
    Ok(wav)
}

fn remove_stale_playback_copies(cache_dir: &Path, max_age: std::time::Duration) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > max_age);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::opus_file::save_opus_file;
    use super::*;

    fn tone(n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| 0.4 * (i as f32 * 0.07).sin())
            .collect::<Vec<_>>()
    }

    #[test]
    fn new_recordings_are_opus_files() {
        assert_eq!(recording_file_name("handy-1"), "handy-1.opus");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(recording_file_name("handy-1"));
        save_recording(&path, &tone(16_000)).unwrap();
        assert_eq!(&std::fs::read(&path).unwrap()[..4], b"OggS");
    }

    #[test]
    fn reads_opus_and_wav_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("old.wav");
        let opus = dir.path().join("new.opus");
        save_wav_file(&wav, &tone(8_000)).unwrap();
        save_opus_file(&opus, &tone(12_345)).unwrap();
        assert_eq!(read_recording_samples(&wav).unwrap().len(), 8_000);
        assert_eq!(read_recording_samples(&opus).unwrap().len(), 12_345);
    }

    #[test]
    fn verifying_checks_the_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(recording_file_name("handy-2"));
        save_recording(&path, &tone(4_000)).unwrap();
        assert!(verify_recording(&path, 4_000).is_ok());
        assert!(verify_recording(&path, 3_999).is_err());
    }

    #[test]
    fn plays_an_opus_recording_as_a_decoded_wav() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("playback");
        let opus = dir.path().join("handy-3.opus");
        save_opus_file(&opus, &tone(10_000)).unwrap();

        let wav = write_playback_wav(&opus, &cache).unwrap();
        assert!(wav.starts_with(&cache), "{wav:?} is in the cache");
        assert_eq!(wav.extension().and_then(|e| e.to_str()), Some("wav"));
        assert_eq!(read_wav_samples(&wav).unwrap().len(), 10_000);
    }

    #[test]
    fn plays_a_wav_recording_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("handy-4.wav");
        save_wav_file(&wav, &tone(1_000)).unwrap();
        let played = write_playback_wav(&wav, &dir.path().join("playback")).unwrap();
        assert_eq!(played, wav);
    }

    /// A tone with an RMS of `level` dBFS.
    fn tone_at(n: usize, level: f32) -> Vec<f32> {
        let amplitude = 10f32.powf(level / 20.0) * std::f32::consts::SQRT_2;
        (0..n)
            .map(|i| amplitude * (i as f32 * 0.07).sin())
            .collect::<Vec<_>>()
    }

    fn rms_dbfs(samples: &[f32]) -> f32 {
        let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
        10.0 * power.log10()
    }

    #[test]
    fn plays_a_quiet_opus_recording_louder_and_leaves_it_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let opus = dir.path().join("handy-5.opus");
        save_opus_file(&opus, &tone_at(32_000, -40.0)).unwrap();
        let bytes = std::fs::read(&opus).unwrap();

        let wav = write_playback_wav(&opus, &dir.path().join("playback")).unwrap();
        let played = rms_dbfs(&read_wav_samples(&wav).unwrap());
        assert!((played + 20.0).abs() <= 1.0, "plays at {played} dBFS");
        assert_eq!(std::fs::read(&opus).unwrap(), bytes, "the recording");
    }

    #[test]
    fn plays_an_opus_recording_at_normal_loudness_sample_for_sample() {
        let dir = tempfile::tempdir().unwrap();
        let opus = dir.path().join("handy-6.opus");
        save_opus_file(&opus, &tone_at(32_000, -15.0)).unwrap();
        let decoded = dir.path().join("decoded.wav");
        save_wav_file(&decoded, &read_opus_samples(&opus).unwrap()).unwrap();

        let wav = write_playback_wav(&opus, &dir.path().join("playback")).unwrap();
        assert_eq!(
            read_wav_samples(&wav).unwrap(),
            read_wav_samples(&decoded).unwrap()
        );
    }

    #[test]
    fn plays_a_quiet_wav_recording_as_a_louder_copy() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("playback");
        let wav = dir.path().join("handy-7.wav");
        save_wav_file(&wav, &tone_at(32_000, -40.0)).unwrap();
        let bytes = std::fs::read(&wav).unwrap();

        let played = write_playback_wav(&wav, &cache).unwrap();
        assert!(played.starts_with(&cache), "{played:?} is in the cache");
        let level = rms_dbfs(&read_wav_samples(&played).unwrap());
        assert!((level + 20.0).abs() <= 0.5, "plays at {level} dBFS");
        assert_eq!(std::fs::read(&wav).unwrap(), bytes, "the recording");
    }

    #[test]
    fn plays_a_wav_it_cannot_measure_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("playback");
        // Damaged: no WAV header.
        let damaged = dir.path().join("handy-8.wav");
        std::fs::write(&damaged, b"not a wave file at all").unwrap();
        assert_eq!(write_playback_wav(&damaged, &cache).unwrap(), damaged);
        // Another format than a recording's: a quiet stereo WAV at 44.1 kHz.
        let stereo = dir.path().join("handy-9.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&stereo, spec).unwrap();
        for s in tone_at(88_200, -40.0) {
            writer.write_sample((s * i16::MAX as f32) as i16).unwrap();
        }
        writer.finalize().unwrap();
        assert_eq!(write_playback_wav(&stereo, &cache).unwrap(), stereo);
    }
}
