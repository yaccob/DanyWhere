//! DanyWhere: the recorder's microphone while a test build has the switch
//! `DANYWHERE_TEST_AUDIO_FILE` set (`danywhere_core::test_audio`): a file
//! played at real-time pace instead of the system's microphone, which is
//! never opened, so macOS shows no microphone in use.
//!
//! It backs the recorder's existing seam, `AudioHost::open_recorder`, with
//! handy-recorder's fake microphone, the one the tests record from. Every
//! stream it opens plays the file from the start: a quarter second of
//! silence first (handy-recorder drops what comes before a recording's
//! `start`), then the file, then silence until the stream closes. A stream
//! kept open between recordings (always-on microphone, lazy close) plays the
//! file only once, at its opening.

use std::sync::Arc;
use std::time::{Duration, Instant};

use danywhere_core::test_audio::{TestAudio, TEST_AUDIO_FILE_ENV};
use handy_recorder::testing::{FakeError, FakeMic};
use handy_recorder::{Channels, Recorder, RecorderConfig};
use log::{error, info, warn};

use crate::audio_toolkit::audio::{decode_audio_file, CaptureSink};
use crate::recorder::{OpenRecorder, RecorderFailureHandler};

/// What an [`OpenRecorder`] gives back.
type Opened = Result<Recorder<CaptureSink>, handy_recorder::Error>;

/// The rate and channels of what the file is decoded to: what a recording
/// takes, so the recorder passes the samples through unchanged.
const RATE: u32 = 16_000;

/// One block of the audio thread: 10 ms.
const BLOCK: usize = RATE as usize / 100;
const BLOCK_TIME: Duration = Duration::from_millis(10);

/// Silence before the file, in blocks: a quarter second, more than a
/// recording takes from opening its stream to its `start`, before which
/// handy-recorder drops what arrives.
const LEAD_IN_BLOCKS: usize = 25;

/// How long opening and closing the fake stream may take.
const OPEN_TIMEOUT: Duration = Duration::from_secs(2);

/// The recorder's microphone for `choice`: `None` for the system's, else
/// the file's, or for a file that can't be played, one that fails every
/// recording. Logs what it chose.
pub fn microphone_for(choice: &TestAudio) -> Option<OpenRecorder> {
    match choice {
        TestAudio::Off => None,
        TestAudio::Ignored => {
            warn!(
                "{TEST_AUDIO_FILE_ENV} is set but ignored: only the test builds Dev and NoAX \
                 take a dictation's audio from a file"
            );
            None
        }
        TestAudio::Unusable { value } => Some(refused(format!(
            "{TEST_AUDIO_FILE_ENV}={value:?} is no absolute path"
        ))),
        TestAudio::File(path) => match decode_audio_file(path) {
            Ok(samples) if !samples.is_empty() => {
                info!(
                    "Test audio: dictations take their audio from {} ({:.1} s) instead of the \
                     microphone ({TEST_AUDIO_FILE_ENV}); the microphone is never opened",
                    path.display(),
                    samples.len() as f64 / RATE as f64
                );
                Some(playing(&path.display().to_string(), samples.into()))
            }
            Ok(_) => Some(refused(format!("{} holds no audio", path.display()))),
            Err(e) => Some(refused(format!("{} can't be read: {e:#}", path.display()))),
        },
    }
}

/// [`without_audio`], logged once when it is chosen.
fn refused(reason: String) -> OpenRecorder {
    error!(
        "Test audio: {reason}; every recording fails instead of using the microphone \
         ({TEST_AUDIO_FILE_ENV})"
    );
    without_audio(reason)
}

/// A microphone that plays `samples` (16 kHz mono) from the start of every
/// stream it opens, at real-time pace, then silence. `name` is what the log
/// calls it.
pub fn playing(name: &str, samples: Arc<[f32]>) -> OpenRecorder {
    let name = name.to_string();
    Arc::new(
        move |config: RecorderConfig, handler: RecorderFailureHandler| -> Opened {
            let mic = FakeMic::new(RATE, 1);
            let recorder = mic.open(from_the_file(config), Some(handler), OPEN_TIMEOUT)?;
            info!(
                "Test audio: playing {name} ({:.1} s) from the start of this stream",
                samples.len() as f64 / RATE as f64
            );
            let samples = Arc::clone(&samples);
            let spawned = std::thread::Builder::new()
                .name("test-audio".to_string())
                .spawn(move || feed(&mic, &samples));
            if let Err(e) = spawned {
                // The recording then gets no audio and fails as a silent
                // microphone does.
                error!("Test audio: can't start the thread that plays the file: {e}");
            }
            Ok(recorder)
        },
    )
}

/// A microphone that fails every recording, saying why: the switch is set
/// but its file can't be played.
pub fn without_audio(reason: String) -> OpenRecorder {
    Arc::new(
        move |config: RecorderConfig, handler: RecorderFailureHandler| -> Opened {
            error!("Test audio: {reason}; this recording fails, the microphone stays closed");
            let mic = FakeMic::new(RATE, 1);
            mic.fail_next_open(FakeError::DeviceNotAvailable);
            mic.open(from_the_file(config), Some(handler), OPEN_TIMEOUT)
        },
    )
}

/// `config` for the file's stream: the fake device in place of the one the
/// settings chose, and its one channel.
fn from_the_file(config: RecorderConfig) -> RecorderConfig {
    RecorderConfig {
        device: None,
        channels: Channels::MixToMono,
        take_headset: false,
        ..config
    }
}

/// Plays the audio thread's part for `mic`'s stream: the lead-in, `samples`
/// and then silence, one block every 10 ms, until the stream closes.
fn feed(mic: &FakeMic, samples: &[f32]) {
    let silence = [0.0f32; BLOCK];
    let blocks = std::iter::repeat_n(&silence[..], LEAD_IN_BLOCKS)
        .chain(samples.chunks(BLOCK))
        .chain(std::iter::repeat(&silence[..]));
    let mut due = Instant::now();
    for block in blocks {
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        if !mic.push(block) {
            // The stream closed.
            return;
        }
        due += BLOCK_TIME;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_toolkit::audio::MicrophoneDevice;
    use crate::recorder::{fake_microphone, AudioHost, AudioRecordingManager};
    use danywhere_core::decode_policy::VadPolicy;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    const BINDING: &str = "transcribe";

    /// A manager over `open_recorder` with `settings`; `listed` is what the
    /// system's microphone list shows.
    fn manager_with(
        open_recorder: OpenRecorder,
        settings: danywhere_core::settings::AppSettings,
        listed: Vec<MicrophoneDevice>,
        forgotten: Arc<Mutex<Vec<String>>>,
    ) -> AudioRecordingManager {
        let unused = fake_microphone::mic();
        let host = AudioHost {
            open_recorder,
            list_microphones: Arc::new(move || Ok(listed.clone())),
            forget_microphone: Arc::new(move |name: &str| {
                forgotten.lock().unwrap().push(name.to_string())
            }),
            ..fake_microphone::host(&unused, settings)
        };
        AudioRecordingManager::with_host(host, Arc::new(|_| {})).expect("a manager")
    }

    fn manager(open_recorder: OpenRecorder) -> AudioRecordingManager {
        manager_with(
            open_recorder,
            fake_microphone::settings(),
            Vec::new(),
            Arc::default(),
        )
    }

    /// Records for about `duration` and gives back what the recording
    /// holds, with the time from start to stop. Nothing plays the audio
    /// thread's part here: the file's microphone delivers by itself.
    fn record_for(rm: &AudioRecordingManager, duration: Duration) -> (Vec<f32>, Duration) {
        let began = Instant::now();
        let _readiness = rm
            .try_start_recording(BINDING, VadPolicy::Disabled, None)
            .expect("the recording starts");
        std::thread::sleep(duration);
        let samples = rm
            .stop_recording(BINDING, rm.cancel_generation())
            .expect("the recording's audio");
        (samples, began.elapsed())
    }

    /// Where the file's audio begins: the first sample that isn't silence.
    fn start_of_audio(samples: &[f32]) -> usize {
        samples
            .iter()
            .position(|s| *s != 0.0)
            .expect("the file's audio is in the recording")
    }

    #[test]
    fn a_recording_holds_the_file_and_then_silence() {
        let file = fake_microphone::speech(4_800); // 0.3 s
        let rm = manager(playing("speech", file.clone().into()));

        let (recorded, _) = record_for(&rm, Duration::from_millis(900));

        let start = start_of_audio(&recorded);
        assert!(
            recorded.len() > start + file.len(),
            "silence follows the file: {} samples, file from {start}",
            recorded.len()
        );
        assert_eq!(
            recorded[start..start + file.len()],
            file[..],
            "the whole file"
        );
        assert!(
            recorded[start + file.len()..].iter().all(|s| *s == 0.0),
            "only silence after the file"
        );
    }

    #[test]
    fn the_file_plays_at_real_time_pace() {
        let file = fake_microphone::speech(64_000); // 4 s
        let rm = manager(playing("speech", file.clone().into()));

        // Over a second, so the recording isn't padded to 1.25 s.
        let (recorded, took) = record_for(&rm, Duration::from_millis(1_500));

        let start = start_of_audio(&recorded);
        let played = recorded.len() - start;
        assert!(
            played < file.len() / 2,
            "a recording of {took:?} holds only part of a 4 s file, got {played} samples"
        );
        assert!(
            recorded.len() as f64 <= (took.as_secs_f64() + 0.05) * RATE as f64,
            "no more audio than the time it ran: {} samples in {took:?}",
            recorded.len()
        );
        assert_eq!(recorded[start..], file[..played], "the file's beginning");
    }

    #[test]
    fn every_recording_plays_the_file_from_its_start() {
        let file = fake_microphone::speech(4_800);
        let rm = manager(playing("speech", file.clone().into()));

        for round in 1..=2 {
            let (recorded, _) = record_for(&rm, Duration::from_millis(700));
            let start = start_of_audio(&recorded);
            assert_eq!(
                recorded[start..start + file.len()],
                file[..],
                "recording {round} holds the whole file"
            );
        }
    }

    #[test]
    fn the_selected_microphone_and_channel_are_neither_opened_nor_forgotten() {
        let file = fake_microphone::speech(4_800);
        let mut settings = fake_microphone::settings();
        settings.selected_microphone = Some("USB Microphone".to_string());
        settings.selected_channel = Some(1);
        let listed = vec![MicrophoneDevice {
            id: "usb-microphone-id".to_string(),
            name: "USB Microphone".to_string(),
            is_default: false,
            channels: Some(2),
            is_monitor: false,
        }];
        let forgotten = Arc::new(Mutex::new(Vec::new()));
        let rm = manager_with(
            playing("speech", file.clone().into()),
            settings,
            listed,
            Arc::clone(&forgotten),
        );

        let (recorded, _) = record_for(&rm, Duration::from_millis(700));

        let start = start_of_audio(&recorded);
        assert_eq!(recorded[start..start + file.len()], file[..]);
        assert!(
            forgotten.lock().unwrap().is_empty(),
            "the selected microphone stays selected"
        );
    }

    #[test]
    fn without_the_switch_or_in_the_release_the_system_microphone_stays() {
        assert!(microphone_for(&TestAudio::Off).is_none());
        assert!(microphone_for(&TestAudio::Ignored).is_none());
    }

    #[test]
    fn a_file_that_cannot_be_read_fails_every_recording() {
        let missing = PathBuf::from("/nonexistent/danywhere-test-audio.wav");
        let rm = manager(microphone_for(&TestAudio::File(missing)).expect("not the microphone"));
        for _ in 0..2 {
            assert!(
                rm.try_start_recording(BINDING, VadPolicy::Disabled, None)
                    .is_err(),
                "no recording, and never the microphone"
            );
        }
    }

    #[test]
    fn a_relative_path_fails_every_recording() {
        let choice = TestAudio::Unusable {
            value: "dictation.wav".to_string(),
        };
        let rm = manager(microphone_for(&choice).expect("not the microphone"));
        assert!(rm
            .try_start_recording(BINDING, VadPolicy::Disabled, None)
            .is_err());
    }

    #[test]
    fn a_wav_file_at_48_khz_in_stereo_comes_through_at_16_khz_mono() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("tone.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).expect("a WAV file");
        // Half a second of 440 Hz.
        for i in 0..24_000 {
            let value = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
            let sample = (value * i16::MAX as f32) as i16;
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let rm = manager(microphone_for(&TestAudio::File(path)).expect("the file"));

        let (recorded, _) = record_for(&rm, Duration::from_millis(900));

        let loud = |s: &f32| s.abs() > 0.01;
        let first = recorded.iter().position(loud).expect("the tone");
        let last = recorded.iter().rposition(loud).expect("the tone");
        let tone = last + 1 - first;
        assert!(
            (7_600..=8_400).contains(&tone),
            "half a second at 16 kHz is about 8000 samples, got {tone}"
        );
        let peak = recorded.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(
            (0.4..=0.6).contains(&peak),
            "the tone keeps its level, got {peak}"
        );
    }
}
