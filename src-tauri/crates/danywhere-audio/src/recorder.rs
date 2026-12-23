use crate::audio_toolkit::audio::arrival_gaps::ArrivalGap;
use crate::audio_toolkit::audio::{
    AudioFrameCallback, LevelCallback, MicrophoneDevice, RecordingSections,
};
use crate::audio_toolkit::vad::{
    frames_for_duration_ms, EarshotVad, SmoothedVad, VAD_OFFLINE_HANGOVER_MS, VAD_ONSET_MS,
    VAD_PREFILL_MS, VAD_STREAMING_HANGOVER_MS,
};
use crate::audio_toolkit::{CaptureSink, CaptureVad, SpeechScorer, VoiceActivityDetector};
use crate::helpers::clamshell;
use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::decode_policy::VadPolicy;
use danywhere_core::dictation_flow::after_start_sound::StartSound;
use danywhere_core::dictation_flow::ports::RecordingFault;
use danywhere_core::dictation_microphone::MicrophoneChoice;
use danywhere_core::notices::{NoticeCode, NoticeOrigin};
use danywhere_core::profiles::ProfileValues;
use danywhere_core::settings::{AppSettings, SettingsFile};
use danywhere_core::surface::Surface;
use handy_recorder::{Channels, EndReason, ErrorKind, Recorder, RecorderConfig, StartError};
use log::{debug, error, info, trace, warn};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub mod input_level;
pub mod note_file;
pub mod output_mute;

use input_level::{InputLevelHost, LevelWorker};
use output_mute::MuteKeeper;
pub use output_mute::OutputMute;

const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const EARSHOT_VAD_THRESHOLD: f32 = 0.5;

const WHISPER_SAMPLE_RATE: usize = 16000;

/// A recording shorter than a second, padded with silence to 1.25 s for the
/// models; an empty one stays empty.
fn padded_if_short(samples: Vec<f32>) -> Vec<f32> {
    if samples.len() < WHISPER_SAMPLE_RATE && !samples.is_empty() {
        let mut padded = samples;
        padded.resize(WHISPER_SAMPLE_RATE * 5 / 4, 0.0);
        padded
    } else {
        samples
    }
}

/// DanyWhere: one line per place a recording is missing audio, with where
/// and how much; never a word of it. handy-recorder's own line before it
/// says that the platform reported an xrun (macOS, Windows, ALSA), or
/// nothing (PulseAudio, PipeWire).
fn log_arrival_gaps(gaps: &[ArrivalGap], received: Duration) {
    for gap in gaps {
        warn!(
            "the recording is missing about {} ms of audio after {:.2} s of its {:.2} s: \
             everything after it arrived that much later, so the platform or the \
             recorder lost it there",
            gap.missing.as_millis(),
            gap.after.as_secs_f64(),
            received.as_secs_f64()
        );
    }
}

/* ──────────────────────────────────────────────────────────────── */

#[derive(Clone, Debug)]
pub enum RecordingState {
    Idle,
    Recording { binding_id: String },
    Stopping,
}

#[derive(Clone, Debug)]
pub enum MicrophoneMode {
    AlwaysOn,
    OnDemand,
}

/// Tracks our forced "mute while recording" so we can restore the user's audio
/// exactly as it was. `did_mute` is true while our mute is active; `prev_muted`
/// is the system mute state captured just before we muted, used to decide
/// whether to unmute on stop (so a system that was already muted stays muted).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct MuteState {
    did_mute: bool,
    prev_muted: Option<bool>,
    /// DanyWhere: our mute is lifted for a feedback sound in the middle of
    /// the recording (the instruction sound) and comes back after it.
    lifted: bool,
}

impl MuteState {
    /// DanyWhere: lifts our mute for a sound. `true`: restore the system's
    /// sound now.
    fn lift(&mut self) -> bool {
        if self.did_mute && !self.lifted {
            self.lifted = true;
            return true;
        }
        false
    }

    /// DanyWhere: puts a lifted mute back. `true`: mute now. Nothing once
    /// our mute ended meanwhile, so a recording that ended during the sound
    /// never leaves the system muted.
    fn put_back(&mut self) -> bool {
        if self.did_mute && self.lifted {
            self.lifted = false;
            return true;
        }
        false
    }

    /// Ends our mute. `true`: restore the system's sound now; not while it
    /// is lifted, since it is restored already.
    fn end(&mut self) -> bool {
        let restore = self.did_mute && !self.lifted;
        self.did_mute = false;
        self.lifted = false;
        restore
    }
}

/// The persisted microphone preference currently in effect. Clamshell and
/// regular selections are kept distinct so losing a clamshell-only device does
/// not erase the user's normal microphone preference.
enum DesiredMicrophone {
    Default,
    Selected(String),
    Clamshell(String),
}

/// Result of resolving the persisted preference to a recorder device ID.
/// `device: None` opens the system default. The unavailable name is populated
/// only when enumeration succeeded and confirmed that the user's regular
/// selected microphone is missing.
struct MicrophoneResolution {
    device: Option<String>,
    /// The ID came from `cached_device`, so it may be stale.
    from_cache: bool,
    unavailable_selected_microphone: Option<String>,
}

/// The VAD detector. A recording borrows it for its sink and `stop` hands it
/// back; a recording whose sink is lost loses it, and the next one reloads it.
enum VadSlot {
    Unloaded,
    Idle(CaptureVad),
    /// Lent to the active recording. Keeps the frame size, so a microphone
    /// opened meanwhile still gets VAD-sized chunks.
    Lent {
        frame_samples: usize,
    },
}

/// An open microphone: the stream is running whether or not it is recording.
struct OpenMicrophone {
    recorder: Recorder<CaptureSink>,
    /// DanyWhere: the device whose input level a recording raises
    /// (`input_level`): the one opened by its id, or the system default's
    /// id as the recorder found it.
    level_device: String,
    /// Set when this recorder fails. Its own flag, so a failure handler that
    /// runs late can't mark a replacement recorder failed.
    failed: Arc<AtomicBool>,
}

impl OpenMicrophone {
    fn needs_reopen(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

/// The notice for a recording that couldn't start.
pub fn recording_notice_code(error: &anyhow::Error) -> NoticeCode {
    match error
        .downcast_ref::<handy_recorder::Error>()
        .map(handy_recorder::Error::kind)
    {
        Some(ErrorKind::PermissionDenied) => NoticeCode::MicPermissionDenied,
        // A missing selected microphone falls back to the default, so this
        // means there is no input device at all.
        Some(ErrorKind::DeviceUnavailable) => NoticeCode::NoMicrophone,
        _ => NoticeCode::RecordingFailed,
    }
}

/// DanyWhere: whether a recording that couldn't start failed at the
/// device or the system's sound, or in DanyWhere's own recorder, which
/// sorts its notice (`NoticeCode::cause`): a device that is missing,
/// busy, refused, gone, silent or stalled, a sound server that restarted
/// or the platform's own error is the person's to look at; the library's
/// processing, a sink that stalled, a recorder asked out of order or for
/// a format or channel it can't give, and any error that isn't the
/// recorder's (the voice detector, a lock) are ours.
pub fn recording_failure_origin(error: &anyhow::Error) -> NoticeOrigin {
    error
        .downcast_ref::<handy_recorder::Error>()
        .map_or(NoticeOrigin::Recorder, |error| origin_of_kind(error.kind()))
}

/// DanyWhere: whose a failure of handy-recorder of `kind` is, at the
/// start or while recording ([`recording_failure_origin`],
/// [`fault_of_failure`]).
fn origin_of_kind(kind: ErrorKind) -> NoticeOrigin {
    match kind {
        ErrorKind::DeviceUnavailable
        | ErrorKind::DeviceBusy
        | ErrorKind::PermissionDenied
        | ErrorKind::OpenTimedOut
        | ErrorKind::NoAudio
        | ErrorKind::DeviceLost
        | ErrorKind::StreamInvalidated
        | ErrorKind::Stalled
        | ErrorKind::CloseTimedOut
        | ErrorKind::Backend => NoticeOrigin::Microphone,
        // A device whose format the library can't read is ours on purpose
        // (the user, 2026-12-19): another microphone gets round it, but we
        // want to hear of the devices DanyWhere can't read.
        ErrorKind::UnsupportedFormat
        | ErrorKind::InvalidChannel
        | ErrorKind::SinkStalled
        | ErrorKind::Processing
        | ErrorKind::AlreadyRecording
        | ErrorKind::NotRecording
        | ErrorKind::StopFromSink => NoticeOrigin::Recorder,
        // A kind a later handy-recorder adds: ours until it is sorted.
        _ => NoticeOrigin::Recorder,
    }
}

/// DanyWhere: how a recording broke off when handy-recorder failed while
/// it ran, by the failure's `kind`: the microphone that went (unplugged, a
/// Bluetooth headset gone, the device stopped), or our own recorder (its
/// audio processing, a sink that stalled), as at a start
/// ([`origin_of_kind`]). The audio before it is kept either way.
pub fn fault_of_failure(kind: ErrorKind) -> RecordingFault {
    match origin_of_kind(kind) {
        NoticeOrigin::Microphone => RecordingFault::MicrophoneLost,
        _ => RecordingFault::RecorderFailed,
    }
}

/* ──────────────────────────────────────────────────────────────── */

/// A fresh voice detector, without Handy's smoothing: what a recording's VAD
/// wraps, and what scores audio for long-form chunking.
pub fn create_detector() -> Result<Box<dyn SpeechScorer>, anyhow::Error> {
    Ok(Box::new(EarshotVad::new(EARSHOT_VAD_THRESHOLD).map_err(
        |e| anyhow::anyhow!("Failed to create EarshotVad: {e}"),
    )?))
}

/// A detector with a recording's smoothing (pre-roll, onset, offline
/// hangover): what keeps speech in a recording, and what cuts the silence
/// out of other audio the same way.
pub fn create_smoothed_detector() -> Result<SmoothedVad, anyhow::Error> {
    Ok(smooth(create_detector()?))
}

/// DanyWhere: a recording's smoothing around `detector`.
fn smooth(detector: Box<dyn VoiceActivityDetector>) -> SmoothedVad {
    // The capture profile is in milliseconds: rounded up to whole frames of
    // the detector, so that no frame size shortens pre-roll, onset or
    // post-speech audio.
    let frame_samples = detector.frame_samples();
    SmoothedVad::new(
        detector,
        frames_for_duration_ms(VAD_PREFILL_MS, frame_samples),
        frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, frame_samples),
        frames_for_duration_ms(VAD_ONSET_MS, frame_samples),
    )
}

fn create_capture_vad() -> Result<CaptureVad, anyhow::Error> {
    Ok(capture_vad(create_smoothed_detector()?))
}

/// DanyWhere: the capture VAD around `smoothed_vad`.
fn capture_vad(smoothed_vad: SmoothedVad) -> CaptureVad {
    let frame_samples = smoothed_vad.frame_samples();
    let offline_hangover_frames = frames_for_duration_ms(VAD_OFFLINE_HANGOVER_MS, frame_samples);
    let streaming_hangover_frames =
        frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, frame_samples);

    info!("Initialized the voice detector ({frame_samples} samples/frame)");

    CaptureVad::new(
        Box::new(smoothed_vad),
        offline_hangover_frames,
        streaming_hangover_frames,
    )
}

/// 16 kHz mono in VAD-frame chunks, from `device` (`None`: the system
/// default). `channel` picks one zero-based input channel; `None` averages
/// them all.
fn microphone_config(
    device: Option<String>,
    channel: Option<u16>,
    take_headset: bool,
    frames_per_chunk: usize,
) -> RecorderConfig {
    RecorderConfig {
        device,
        channels: channel.map_or(Channels::MixToMono, Channels::Only),
        frames_per_chunk: Some(frames_per_chunk),
        take_headset,
        ..RecorderConfig::speech()
    }
}

fn open_microphone(
    open: &OpenRecorder,
    config: RecorderConfig,
) -> Result<OpenMicrophone, handy_recorder::Error> {
    let failed = Arc::new(AtomicBool::new(false));
    let device = config.device.clone();
    let recorder = open(config, {
        let failed = Arc::clone(&failed);
        // handy-recorder logs the failure. The stream is rebuilt on the next
        // start; a recording in progress keeps the audio captured before it.
        Box::new(move |_| failed.store(true, Ordering::Release))
    })?;
    let level_device = device.unwrap_or_else(|| recorder.info().device.id.clone());
    Ok(OpenMicrophone {
        recorder,
        level_device,
        failed,
    })
}

/// Opens with the selected channel, or averages all channels if the device
/// doesn't have it (a different microphone than the one it was chosen on).
fn open_microphone_on_channel(
    open: &OpenRecorder,
    device: Option<String>,
    channel: Option<u16>,
    take_headset: bool,
    frames_per_chunk: usize,
) -> Result<OpenMicrophone, handy_recorder::Error> {
    match open_microphone(
        open,
        microphone_config(device.clone(), channel, take_headset, frames_per_chunk),
    ) {
        Err(error) if error.kind() == ErrorKind::InvalidChannel => {
            warn!("{error}; averaging all input channels instead");
            open_microphone(
                open,
                microphone_config(device, None, take_headset, frames_per_chunk),
            )
        }
        result => result,
    }
}

/// DanyWhere: what a recorder the manager opens calls when it fails.
pub type RecorderFailureHandler = Box<dyn FnOnce(handy_recorder::Error) + Send + 'static>;

/// DanyWhere: opens the microphone: `Recorder::open_with_failure_handler`
/// in the app, a fake microphone in tests (`handy_recorder::testing`).
pub type OpenRecorder = Arc<
    dyn Fn(
            RecorderConfig,
            RecorderFailureHandler,
        ) -> Result<Recorder<CaptureSink>, handy_recorder::Error>
        + Send
        + Sync,
>;

/// DanyWhere: the system's microphone, as the app opens it. The test
/// builds' switch puts a file in its place (`crate::test_audio`).
pub fn system_microphone() -> OpenRecorder {
    Arc::new(Recorder::open_with_failure_handler)
}

/// DanyWhere: what the manager takes from the app, as functions, so a test
/// can build one without it ([`AudioRecordingManager::with_host`]);
/// [`AudioRecordingManager::new`] wires them to the system and the ports
/// it is given.
#[derive(Clone)]
pub struct AudioHost {
    /// The stored settings, read each time they are needed.
    pub settings: Arc<dyn Fn() -> AppSettings + Send + Sync>,
    /// Clears the selected microphone of this name from the settings after
    /// the default stood in for it.
    pub forget_microphone: Arc<dyn Fn(&str) + Send + Sync>,
    /// A recording's VAD.
    pub create_vad: Arc<dyn Fn() -> Result<CaptureVad, anyhow::Error> + Send + Sync>,
    pub open_recorder: OpenRecorder,
    /// The microphones there are now (`audio_toolkit::audio::list_microphones`),
    /// to find the selected or the clamshell microphone by its name.
    pub list_microphones:
        Arc<dyn Fn() -> Result<Vec<MicrophoneDevice>, anyhow::Error> + Send + Sync>,
    /// Whether this Mac's lid is closed (`clamshell::is_clamshell`); asked
    /// only while a clamshell microphone is set.
    pub is_clamshell: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Spectrum levels for the overlay.
    pub on_levels: LevelCallback,
    /// DanyWhere: the system's output devices and the note of a mute
    /// ([`OutputMute::system`]); a test's fakes, so no test touches the
    /// sound of the computer it runs on.
    pub output_mute: OutputMute,
    /// DanyWhere: the microphone's input level and the note of a raised
    /// one ([`InputLevelHost::system`]); a test's fakes, so no test touches
    /// the level of the computer it runs on.
    pub input_level: InputLevelHost,
}

/// Keep persisted settings and the UI aligned with a successful runtime
/// fallback. Re-read first so recovery cannot clear a microphone the user
/// selected concurrently while the stream was being rebuilt.
///
/// The windows hear of it as of every stored change.
fn forget_microphone(settings_file: &dyn SettingsFile, unavailable_name: &str) {
    let _ = danywhere_core::settings::update(settings_file, |settings| {
        if settings.selected_microphone.as_deref() != Some(unavailable_name) {
            // Chosen anew meanwhile: nothing to write.
            return Err("another microphone".to_string());
        }
        settings.selected_microphone = None;
        Ok(())
    });
}

/* ──────────────────────────────────────────────────────────────── */

/// DanyWhere: the first section of a recording cut in two
/// ([`AudioRecordingManager::split_recording`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedSection {
    pub samples: Vec<f32>,
    /// The microphone sent only digital silence during the section.
    pub input_silent: bool,
    /// The detector heard a voice in it, not only the hangover of speech
    /// before (`audio_toolkit::SplitSection::heard_speech`).
    pub speech: bool,
    /// When how many of its samples were kept
    /// (`audio_toolkit::SplitSection::timeline`).
    pub timeline: danywhere_core::piece_cuts::Timeline,
}

// DanyWhere: a recording's first-sample notification, a value of the core
// since the dictation ports were cleaned (`dictation_start`).
use danywhere_core::dictation_start::RecordingReadiness;

#[derive(Clone)]
pub struct AudioRecordingManager {
    /// Never assign through this directly — route every write through
    /// `set_state()`, which keeps `recording_active` in sync.
    state: Arc<Mutex<RecordingState>>,
    mode: Arc<Mutex<MicrophoneMode>>,
    /// DanyWhere: the app's settings, microphone and VAD, or a test's.
    host: AudioHost,

    recorder: Arc<Mutex<Option<OpenMicrophone>>>,
    vad: Arc<Mutex<VadSlot>>,
    /// Zero-based input channel to record, or `None` to average them all.
    /// Held here rather than read from settings, which are persisted only
    /// after a channel change reopens successfully.
    selected_channel: Arc<Mutex<Option<u16>>>,
    /// Hold a Bluetooth headset on this Mac while recording. Held here for
    /// the same reason as `selected_channel`.
    airpods_mode: Arc<AtomicBool>,
    /// VAD-passed frames for live streaming, handed to the core's port
    /// `LiveFrames` (the transcription's stream router), captured directly.
    on_audio: AudioFrameCallback,
    is_open: Arc<Mutex<bool>>,
    is_recording: Arc<Mutex<bool>>,
    mute_state: Arc<Mutex<MuteState>>,
    /// DanyWhere: which device the mute is on and its note
    /// (`output_mute`); locked inside `mute_state`, never around it.
    mute_keeper: Arc<Mutex<MuteKeeper>>,
    close_generation: Arc<AtomicU64>,
    cancel_generation: Arc<AtomicU64>,
    /// Lock-free mirror of "is the state in {Recording, Stopping}",
    /// maintained by `set_state()`. The hot-path `is_recording()` reads THIS
    /// instead of the std `state` mutex, so a UI poll can no longer deadlock
    /// the main/webview thread when a worker holds `state` across a slow
    /// CoreAudio open/close.
    recording_active: Arc<AtomicBool>,
    /// Invalidates asynchronous first-sample UI/chime work when a recording is
    /// stopped or cancelled. This prevents a slow device from producing a late
    /// "ready" indication for a session the user already ended.
    capture_generation: Arc<AtomicU64>,
    /// DanyWhere: the start sound of the recording that got readiness of
    /// this generation, as its cues noted it (`note_start_sound`).
    start_sound: Arc<Mutex<(u64, StartSound)>>,
    /// Resolution of a *named* microphone (selected or clamshell) to its
    /// recorder device ID, cached so on-demand recording starts skip an extra
    /// device enumeration. Keyed by the resolved name, so a settings change
    /// misses naturally; cleared when an open fails (device unplugged) so the
    /// retry re-enumerates. The system-default case is never cached — the
    /// recorder resolves the current default itself.
    cached_device: Arc<Mutex<Option<(String, String)>>>,
    /// The last recording was all-zero samples, not just audio without speech.
    last_input_silent: Arc<AtomicBool>,
    /// DanyWhere: the detector heard a voice in the last recording (its last
    /// section, after a cut): `RecordedSection::speech`.
    last_heard_speech: Arc<AtomicBool>,
    /// DanyWhere: when how many samples of the last stopped recording were
    /// kept (`last_timeline`).
    last_timeline: Arc<Mutex<danywhere_core::piece_cuts::Timeline>>,
    /// DanyWhere: where the last stopped recording is missing audio
    /// (`last_arrival_gaps`).
    last_arrival_gaps: Arc<Mutex<Vec<ArrivalGap>>>,
    /// DanyWhere: how the last stopped recording broke off before it was
    /// stopped, if it did (`last_recording_fault`).
    last_fault: Arc<Mutex<Option<RecordingFault>>>,
    /// DanyWhere: what the open stream was opened with, so a recording whose
    /// profile has another microphone opens it again (`dictation_microphone`).
    opened_for: Arc<Mutex<Option<MicrophoneChoice>>>,
    /// DanyWhere: the running recording's sections, to cut it in two
    /// (`split_recording`); `None` while none runs.
    sections: Arc<Mutex<Option<RecordingSections>>>,
    /// DanyWhere: the values of the running recording's own profile
    /// (`app_profiles`), given to `try_start_recording`: its microphone and
    /// its switch for muting apply until the recording ends. `None`: the
    /// stored settings apply.
    recording_values: Arc<Mutex<Option<ProfileValues>>>,
    /// DanyWhere: raises the microphone's input level for a recording and
    /// puts it back (`input_level`), on a thread of its own.
    level: LevelWorker,
}

impl AudioRecordingManager {
    /* ---------- construction ------------------------------------------------ */

    /// The system's devices: the settings in `settings`, the selected
    /// device opened through `microphone` ([`system_microphone`], or a test
    /// build's file), levels to the overlay (`surface`) and frames to the
    /// live stream (`live_frames`, the core's port that the transcription
    /// implements). Needs no app (layer rework, step 1e-a)
    /// and nothing of the transcription (strand A2).
    pub fn new(
        live_frames: Arc<dyn LiveFrames>,
        settings: Arc<dyn SettingsFile + Send + Sync>,
        surface: Arc<dyn Surface>,
        microphone: OpenRecorder,
        input_level: InputLevelHost,
        output_mute: OutputMute,
    ) -> Result<Self, anyhow::Error> {
        let forget_settings = Arc::clone(&settings);
        let host = AudioHost {
            settings: Arc::new(move || danywhere_core::settings::load(&*settings)),
            forget_microphone: Arc::new(move |name: &str| {
                forget_microphone(&*forget_settings, name)
            }),
            create_vad: Arc::new(create_capture_vad),
            open_recorder: microphone,
            list_microphones: Arc::new(crate::audio_toolkit::audio::list_microphones),
            is_clamshell: Arc::new(|| clamshell::is_clamshell().unwrap_or(false)),
            on_levels: Arc::new(move |levels| surface.show_levels(&levels)),
            output_mute,
            input_level,
        };
        Self::with_host(host, Arc::new(move |frame| live_frames.feed(frame)))
    }

    /// DanyWhere: a manager without the app: `host` gives it settings,
    /// microphone and VAD, `on_audio` takes the frames for a live stream.
    pub fn with_host(host: AudioHost, on_audio: AudioFrameCallback) -> Result<Self, anyhow::Error> {
        let settings = (host.settings)();
        let mode = if settings.always_on_microphone {
            MicrophoneMode::AlwaysOn
        } else {
            MicrophoneMode::OnDemand
        };

        // DanyWhere: its first job puts back a level that a run which
        // ended without its put-back raised.
        let level = LevelWorker::start(&host.input_level);
        let mute_keeper = Arc::new(Mutex::new(MuteKeeper::new(&host.output_mute)));
        // DanyWhere: gives back an output that a run which ended without
        // giving it back muted, on a thread of its own, so a slow device
        // (a process on Linux) doesn't delay the start; a recording's mute
        // waits for it.
        {
            let keeper = Arc::clone(&mute_keeper);
            let spawned = std::thread::Builder::new()
                .name("output-mute".into())
                .spawn(move || keeper.lock().unwrap().recover());
            if let Err(error) = spawned {
                warn!("No thread to give back a muted output ({error}); the next mute does");
            }
        }
        let manager = Self {
            state: Arc::new(Mutex::new(RecordingState::Idle)),
            mode: Arc::new(Mutex::new(mode.clone())),
            host,

            recorder: Arc::new(Mutex::new(None)),
            vad: Arc::new(Mutex::new(VadSlot::Unloaded)),
            selected_channel: Arc::new(Mutex::new(settings.selected_channel)),
            airpods_mode: Arc::new(AtomicBool::new(settings.airpods_mode)),
            on_audio,
            is_open: Arc::new(Mutex::new(false)),
            is_recording: Arc::new(Mutex::new(false)),
            mute_state: Arc::new(Mutex::new(MuteState::default())),
            mute_keeper,
            close_generation: Arc::new(AtomicU64::new(0)),
            cancel_generation: Arc::new(AtomicU64::new(0)),
            recording_active: Arc::new(AtomicBool::new(false)),
            capture_generation: Arc::new(AtomicU64::new(0)),
            start_sound: Arc::default(),
            cached_device: Arc::new(Mutex::new(None)),
            last_input_silent: Arc::new(AtomicBool::new(false)),
            last_heard_speech: Arc::new(AtomicBool::new(false)),
            last_timeline: Arc::new(Mutex::new(Default::default())),
            last_arrival_gaps: Arc::new(Mutex::new(Vec::new())),
            last_fault: Arc::new(Mutex::new(None)),
            opened_for: Arc::new(Mutex::new(None)),
            sections: Arc::new(Mutex::new(None)),
            recording_values: Arc::new(Mutex::new(None)),
            level,
        };

        // Always-on?  Open immediately. DanyWhere: a microphone that can't
        // be opened now (none plugged in, access refused) doesn't stop the
        // app from starting (review finding 8): the first recording opens
        // it, or reports why it can't.
        if matches!(mode, MicrophoneMode::AlwaysOn) {
            if let Err(e) = manager.start_microphone_stream() {
                warn!("The always-on microphone couldn't be opened at the start: {e}");
            }
        }

        Ok(manager)
    }

    /* ---------- helper methods --------------------------------------------- */

    /// The persisted microphone preference currently in effect. Only runs the
    /// clamshell probe (the host's `is_clamshell`, in the app an `ioreg`
    /// subprocess, ~10-20ms) when a clamshell microphone is actually
    /// configured. DanyWhere: for the closed lid, nothing stored is the
    /// microphone used otherwise, and "Default" (the device lists' name,
    /// also written "default") is the system's default device.
    fn desired_microphone(&self, settings: &AppSettings) -> DesiredMicrophone {
        if let Some(clamshell_microphone) = &settings.clamshell_microphone {
            let clamshell_started = Instant::now();
            let is_clamshell = (self.host.is_clamshell)();
            debug!(
                "device resolve: clamshell_check={:?} (clamshell={})",
                clamshell_started.elapsed(),
                is_clamshell
            );
            if is_clamshell {
                return match clamshell_microphone.as_str() {
                    "Default" | "default" => DesiredMicrophone::Default,
                    name => DesiredMicrophone::Clamshell(name.to_string()),
                };
            }
        }
        match &settings.selected_microphone {
            Some(name) => DesiredMicrophone::Selected(name.clone()),
            None => DesiredMicrophone::Default,
        }
    }

    /// DanyWhere: whether the microphone a recording would open now is a
    /// Bluetooth one (`audio_toolkit::audio::transport`), for a hold
    /// shortcut's secret start.
    pub fn wanted_microphone_is_bluetooth(&self) -> bool {
        let (settings, _) = self.wanted_microphone();
        let name = match self.desired_microphone(&settings) {
            DesiredMicrophone::Default => None,
            DesiredMicrophone::Selected(name) | DesiredMicrophone::Clamshell(name) => Some(name),
        };
        crate::audio_toolkit::audio::transport::is_bluetooth_input(name.as_deref())
    }

    pub fn invalidate_device_cache(&self) {
        *self.cached_device.lock().unwrap() = None;
    }

    /// DanyWhere: the settings a stream resolves its device with and the
    /// microphone it opens: the running recording's own profile's while it
    /// has one (`recording_values`), else the settings in use with the
    /// channel and headset option held here (`dictation_microphone::choose`).
    fn wanted_microphone(&self) -> (AppSettings, MicrophoneChoice) {
        danywhere_core::dictation_microphone::choose(
            &(self.host.settings)(),
            *self.selected_channel.lock().unwrap(),
            self.airpods_mode.load(Ordering::Acquire),
            self.recording_values.lock().unwrap().as_ref(),
        )
    }

    /// DanyWhere: takes the channel and headset option of the profile now
    /// in use (`profile_effects`) and opens a warm stream again when it was
    /// opened with another microphone. Refused while recording.
    pub fn use_profile_microphone(
        &self,
        channel: Option<u16>,
        take_headset: bool,
    ) -> Result<(), anyhow::Error> {
        let state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Idle) {
            return Err(anyhow::anyhow!(
                "Cannot change the microphone while recording"
            ));
        }
        *self.selected_channel.lock().unwrap() = channel;
        self.airpods_mode.store(take_headset, Ordering::Release);
        self.invalidate_device_cache();
        let was_open = *self.is_open.lock().unwrap();
        if was_open {
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            // Reopens only when the stream has another microphone.
            self.start_microphone_stream()?;
        }
        drop(state);
        Ok(())
    }

    fn resolve_microphone_device(&self, settings: &AppSettings) -> MicrophoneResolution {
        let desired = self.desired_microphone(settings);
        let (device_name, selected_microphone) = match desired {
            DesiredMicrophone::Default => {
                debug!("device resolve: system default");
                return MicrophoneResolution {
                    device: None,
                    from_cache: false,
                    unavailable_selected_microphone: None,
                };
            }
            DesiredMicrophone::Selected(name) => (name.clone(), Some(name)),
            DesiredMicrophone::Clamshell(name) => (name, None),
        };

        // Cache hit: skip the enumeration. A stale ID (device unplugged)
        // fails at open, where the caller invalidates and retries fresh.
        if let Some((cached_name, id)) = self.cached_device.lock().unwrap().as_ref() {
            if *cached_name == device_name {
                debug!("device resolve: cache hit for '{}'", device_name);
                return MicrophoneResolution {
                    device: Some(id.clone()),
                    from_cache: true,
                    unavailable_selected_microphone: None,
                };
            }
        }

        // Only report a selected microphone as unavailable when enumeration
        // itself succeeded. A backend enumeration error may be transient and
        // must not erase the user's persisted preference.
        let enumerate_started = Instant::now();
        let (device, enumeration_succeeded) = match (self.host.list_microphones)() {
            Ok(devices) => (
                devices
                    .into_iter()
                    .find(|d| d.name == device_name)
                    .map(|d| d.id),
                true,
            ),
            Err(e) => {
                debug!("Failed to list devices, using default: {}", e);
                (None, false)
            }
        };
        debug!(
            "device resolve: enumerate={:?} (found={})",
            enumerate_started.elapsed(),
            device.is_some()
        );
        if let Some(id) = &device {
            *self.cached_device.lock().unwrap() = Some((device_name, id.clone()));
        }

        let unavailable_selected_microphone = if enumeration_succeeded && device.is_none() {
            selected_microphone
        } else {
            None
        };
        MicrophoneResolution {
            device,
            from_cache: false,
            unavailable_selected_microphone,
        }
    }

    /// Keep persisted settings and the UI aligned with a successful runtime
    /// fallback (the host's `forget_microphone`).
    fn persist_default_microphone_after_fallback(&self, unavailable_name: &str) {
        (self.host.forget_microphone)(unavailable_name);
    }

    fn schedule_lazy_close(&self) {
        let gen = self.close_generation.fetch_add(1, Ordering::SeqCst) + 1;
        // DanyWhere: a clone shares every piece of state with this manager.
        let rm = self.clone();
        // DanyWhere: a close after a tap-through key's tap, which may be a
        // key typed as such, says nothing of when it was typed: its lines
        // are held and forgotten (`tapped_key_log`); after a dictation they
        // go out as before.
        let quiet = danywhere_core::tapped_key_log::holding();
        std::thread::spawn(move || {
            if quiet {
                danywhere_core::tapped_key_log::begin();
            }
            std::thread::sleep(STREAM_IDLE_TIMEOUT);
            // Hold state lock across the check AND close to serialize against
            // try_start_recording, preventing a race where the stream is closed
            // under an active recording.
            let state = rm.state.lock().unwrap();
            if rm.close_generation.load(Ordering::SeqCst) == gen
                && matches!(*state, RecordingState::Idle)
            {
                // stop_microphone_stream does not acquire the state lock,
                // so holding it here is safe (no deadlock).
                info!(
                    "Closing idle microphone stream after {:?}",
                    STREAM_IDLE_TIMEOUT
                );
                rm.stop_microphone_stream();
            }
            drop(state);
            danywhere_core::tapped_key_log::forget();
        });
    }

    /* ---------- VAD --------------------------------------------------------- */

    pub fn preload_vad(&self) -> Result<(), anyhow::Error> {
        let mut vad = self.vad.lock().unwrap();
        if matches!(*vad, VadSlot::Unloaded) {
            *vad = VadSlot::Idle((self.host.create_vad)()?);
        }
        Ok(())
    }

    /// Samples per VAD frame: the chunk size the microphone is opened with.
    fn vad_frame_samples(&self) -> Result<usize, anyhow::Error> {
        self.preload_vad()?;
        match &*self.vad.lock().unwrap() {
            VadSlot::Idle(vad) => Ok(vad.frame_samples()),
            VadSlot::Lent { frame_samples } => Ok(*frame_samples),
            VadSlot::Unloaded => unreachable!("preload_vad just loaded it"),
        }
    }

    /// Lends the detector to a recording.
    /// Lends the detector to a new recording. Called only while idle.
    fn lend_vad(&self) -> Result<CaptureVad, anyhow::Error> {
        {
            let mut slot = self.vad.lock().unwrap();
            // No recording is active, so a lent detector went with a lost sink.
            if matches!(*slot, VadSlot::Lent { .. }) {
                warn!("The last recording did not return its VAD detector; reloading it");
                *slot = VadSlot::Unloaded;
            }
        }
        self.preload_vad()?;
        let mut slot = self.vad.lock().unwrap();
        match std::mem::replace(&mut *slot, VadSlot::Unloaded) {
            VadSlot::Idle(vad) => {
                *slot = VadSlot::Lent {
                    frame_samples: vad.frame_samples(),
                };
                Ok(vad)
            }
            other => {
                *slot = other;
                Err(anyhow::anyhow!("VAD is not available"))
            }
        }
    }

    fn return_vad(&self, vad: CaptureVad) {
        *self.vad.lock().unwrap() = VadSlot::Idle(vad);
    }

    /* ---------- microphone life-cycle -------------------------------------- */

    /// DanyWhere: whether the system's sound is muted while recording: the
    /// switch of the recording's own profile, if it has one, else the
    /// stored one. The start decides it from the dictation's settings now
    /// (`dictation_start`); the tests read here which values the recording
    /// keeps.
    #[cfg(test)]
    fn mutes_while_recording(&self) -> bool {
        danywhere_core::app_profiles::with_values(
            &(self.host.settings)(),
            self.recording_values.lock().unwrap().as_ref(),
        )
        .mute_while_recording
    }

    /// DanyWhere: mutes the system's sound for the recording that starts,
    /// before its microphone opens, as the dictation's start decided from
    /// its settings (`dictation_start`); the stop, a cancel or a start that
    /// doesn't record ends it ([`remove_mute`](Self::remove_mute)).
    pub fn mute_for_recording(&self) {
        let mut mute_guard = self.mute_state.lock().unwrap();
        // Already muted for this recording: don't re-snapshot, or the
        // snapshot would hold our own mute and strand the sound muted.
        if mute_guard.did_mute {
            return;
        }
        // Noted before it is muted (`output_mute`).
        let Some(before) = self.mute_keeper.lock().unwrap().mute() else {
            debug!("No output to mute");
            return;
        };
        mute_guard.prev_muted = before.as_read();
        mute_guard.did_mute = true;
        mute_guard.lifted = false;
        debug!("Mute applied (prev_muted={:?})", mute_guard.prev_muted);
    }

    /// Removes mute if it was applied, restoring the system's prior mute state
    /// (a system already muted before recording stays muted, one the person
    /// turned on meanwhile isn't touched), and the note with it.
    pub fn remove_mute(&self) {
        let mut mute_guard = self.mute_state.lock().unwrap();
        let give_back = mute_guard.end();
        self.mute_keeper.lock().unwrap().end(give_back);
        if give_back {
            debug!(
                "Mute removed (restored prev_muted={:?})",
                mute_guard.prev_muted
            );
        }
    }

    /// DanyWhere: lifts the mute while recording for a feedback sound in
    /// the middle of the recording (the instruction sound);
    /// [`put_mute_back`](Self::put_mute_back) after it.
    pub fn lift_mute(&self) {
        let mut mute_guard = self.mute_state.lock().unwrap();
        if mute_guard.lift() {
            self.mute_keeper.lock().unwrap().lift();
            debug!("Mute lifted for a feedback sound");
        }
    }

    /// DanyWhere: mutes again after [`lift_mute`](Self::lift_mute), unless
    /// the recording's mute ended meanwhile.
    pub fn put_mute_back(&self) {
        let mut mute_guard = self.mute_state.lock().unwrap();
        if mute_guard.put_back() {
            self.mute_keeper.lock().unwrap().put_back();
            debug!("Mute put back after a feedback sound");
        }
    }

    /// DanyWhere: at the app's end, however it ends (`RunEvent::Exit`, a
    /// restart, the updater, a signal): gives back what DanyWhere changed
    /// in the system, a muted output and a raised input level, waiting for
    /// each two seconds at most (the level's own thread works while the
    /// sound is given back). A recording still running keeps recording.
    pub fn put_back_at_exit(&self) {
        // The level's put-back runs on its own thread meanwhile.
        self.level.put_back();
        self.put_sound_back_now();
        self.put_input_level_back_now();
    }

    /// DanyWhere: gives back an output the recording muted, and one an
    /// earlier run left muted where it can go now, on a thread of its own,
    /// waiting for it two seconds at most: a device that doesn't answer
    /// doesn't hold the app's end up, and the note stays for the next
    /// start.
    pub fn put_sound_back_now(&self) {
        let manager = self.clone();
        let (done, finished) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("output-mute-exit".into())
            .spawn(move || {
                manager.remove_mute();
                manager.mute_keeper.lock().unwrap().recover();
                let _ = done.send(());
            });
        if let Err(error) = spawned {
            warn!("No thread to give the sound back ({error}); the next start does");
            return;
        }
        if finished.recv_timeout(Duration::from_secs(2)).is_err() {
            warn!("The sound wasn't given back in time; the next start gives it back");
        }
    }

    /// DanyWhere: waits until a muted output left by an earlier run was
    /// given back, as the start's own thread does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn settle_output_mute(&self) {
        self.mute_keeper.lock().unwrap().recover();
    }

    /// DanyWhere: raises the input level of the microphone the recording
    /// that got readiness `generation` records from, as the dictation's
    /// start decided from its settings (`dictation_start`,
    /// `raise_microphone_level`). Called once its recorder runs, and done on
    /// the level's own thread, so the start isn't delayed: the samples
    /// before the new level takes effect are recorded at the old one, none
    /// is lost or changed. Nothing once that recording ended or another
    /// began; its end puts the level back ([`set_state`](Self::set_state)).
    pub fn raise_input_level(&self, generation: u64) {
        // Under the state lock, so the put-back of the recording's end
        // can't be asked for before this raise.
        let state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Recording { .. })
            || !self.is_recording_readiness_current(generation)
        {
            debug!("No level to raise: the recording ended");
            return;
        }
        if let Some(microphone) = self.recorder.lock().unwrap().as_ref() {
            self.level.raise(&microphone.level_device);
        }
        drop(state);
    }

    /// DanyWhere: puts a raised input level back now, waiting for it two
    /// seconds at most. A recording still running keeps recording at the
    /// level as it was.
    pub fn put_input_level_back_now(&self) {
        self.level.put_back();
        if !self.level.settle(Duration::from_secs(2)) {
            warn!("The microphone's level wasn't put back in time; the next start puts it back");
        }
    }

    /// DanyWhere: waits until the level's jobs asked for so far are done.
    #[cfg(any(test, feature = "test-support"))]
    pub fn settle_input_level(&self) {
        assert!(
            self.level.settle(Duration::from_secs(5)),
            "the level's jobs are done"
        );
    }

    pub fn start_microphone_stream(&self) -> Result<(), anyhow::Error> {
        let mut open_flag = self.is_open.lock().unwrap();
        // DanyWhere: the microphone of the dictation's profile, if it has
        // its own (`dictation_microphone`).
        let (settings, wanted) = self.wanted_microphone();
        if *open_flag {
            // `is_open` only records that we opened a stream, not that it is
            // still running. If the recorder has since failed (mic unplugged,
            // stalled, permission revoked), rebuild it before the next
            // recording instead of handing the caller a failed recorder.
            let needs_reopen = self
                .recorder
                .lock()
                .unwrap()
                .as_ref()
                .is_none_or(OpenMicrophone::needs_reopen);
            // DanyWhere: or it was opened with another profile's microphone.
            let other_microphone = self.opened_for.lock().unwrap().as_ref() != Some(&wanted);

            if !needs_reopen && !other_microphone {
                // trace, not debug: with the aliveness check in
                // try_start_recording this now fires on every keypress in
                // always-on mode.
                trace!("Microphone stream already active");
                return Ok(());
            }

            if needs_reopen {
                warn!("Microphone stream failed; reopening");
            } else {
                info!("Opening the microphone of the dictation's profile");
            }

            // Torn down inline rather than via stop_microphone_stream(), which
            // takes the `is_open` lock we are already holding. DanyWhere:
            // the output's mute stays: it is the recording's that starts,
            // taken before its microphone opens (`mute_for_recording`).
            let failed = self.recorder.lock().unwrap().take();
            if let Some(microphone) = failed {
                self.close_microphone(microphone);
            }
            *open_flag = false;
            self.invalidate_device_cache();
            // Fall through to the same fresh resolution and fallback path used
            // when an on-demand stream opens after its device was unplugged.
        }

        let start_time = Instant::now();

        // DanyWhere: a mute in place is the recording's that starts, taken
        // before its microphone opens (`mute_for_recording`), and stays; the
        // previous stream restored its own on close.

        // Get the selected device from settings, considering clamshell mode.
        // No pre-flight enumeration here: when nothing is configured the
        // recorder resolves the system default itself, and a machine with no
        // input devices at all fails inside open() with `DeviceUnavailable`.
        let resolve_started = Instant::now();
        let mut resolution = self.resolve_microphone_device(&settings);
        let resolve_elapsed = resolve_started.elapsed();

        // Ensure VAD is loaded if it wasn't for whatever reason; its frame
        // size is the chunk size.
        let vad_started = Instant::now();
        let frames_per_chunk = self.vad_frame_samples()?;
        let vad_elapsed = vad_started.elapsed();

        let (channel, take_headset) = (wanted.channel, wanted.take_headset);
        let open_started = Instant::now();
        let microphone = match open_microphone_on_channel(
            &self.host.open_recorder,
            resolution.device.clone(),
            channel,
            take_headset,
            frames_per_chunk,
        ) {
            Err(first_err) if resolution.from_cache => {
                // The cached device ID may have gone stale (unplugged).
                // Re-resolve from a fresh enumeration and retry once before
                // surfacing the error.
                warn!("Recorder open failed ({first_err}); re-resolving device and retrying once");
                self.invalidate_device_cache();
                resolution = self.resolve_microphone_device(&settings);
                open_microphone_on_channel(
                    &self.host.open_recorder,
                    resolution.device.clone(),
                    channel,
                    take_headset,
                    frames_per_chunk,
                )
            }
            result => result,
        }?;
        debug!(
            "mic stream breakdown: device_resolve={:?} vad_ensure={:?} open={:?}",
            resolve_elapsed,
            vad_elapsed,
            open_started.elapsed()
        );
        *self.recorder.lock().unwrap() = Some(microphone);
        *self.opened_for.lock().unwrap() = Some(wanted);

        *open_flag = true;
        if let Some(unavailable_name) = resolution.unavailable_selected_microphone {
            // Do this only after the default stream opened successfully. A
            // failed fallback must not erase the user's microphone preference.
            self.persist_default_microphone_after_fallback(&unavailable_name);
        }
        // The stream is running, but the device may not be delivering audio
        // yet (Bluetooth can take seconds); a recording's readiness waits for
        // its first chunk.
        info!(
            "Microphone stream initialized in {:?}",
            start_time.elapsed()
        );
        Ok(())
    }

    pub fn stop_microphone_stream(&self) {
        let mut open_flag = self.is_open.lock().unwrap();
        if !*open_flag {
            return;
        }

        self.remove_mute();

        let microphone = self.recorder.lock().unwrap().take();
        if let Some(microphone) = microphone {
            self.close_microphone(microphone);
        }

        *open_flag = false;
        debug!("Microphone stream stopped");
    }

    /// Closes a microphone, first discarding any recording on it (its
    /// detector comes back).
    fn close_microphone(&self, microphone: OpenMicrophone) {
        let mut is_recording = self.is_recording.lock().unwrap();
        if *is_recording {
            let _ = self.collect_recording(&microphone);
            *is_recording = false;
        }
        if let Err(e) = microphone.recorder.close() {
            warn!("Closing the microphone failed: {e}");
        }
    }

    /// Stops the recording on `microphone`, returning its audio and taking
    /// back the detector it borrowed. DanyWhere: notes how it broke off
    /// before this stop, if it did (`last_recording_fault`).
    fn collect_recording(&self, microphone: &OpenMicrophone) -> Vec<f32> {
        match microphone.recorder.stop() {
            Ok(stopped) => {
                let fault = match &stopped.end_reason {
                    EndReason::StopCalled => None,
                    EndReason::RecorderFailed(error) => {
                        microphone.failed.store(true, Ordering::Release);
                        warn!("Recording cut short by a failure of the microphone or the recorder; keeping the audio before it: {error}");
                        Some(fault_of_failure(error.kind()))
                    }
                    EndReason::SinkPanicked(message) => {
                        error!("Recording cut short; audio processing panicked: {message}");
                        Some(RecordingFault::StopFailed)
                    }
                };
                *self.last_fault.lock().unwrap() = fault;
                if stopped.dropped_frames > 0 {
                    warn!(
                        "Recording completed after dropping {} microphone frames",
                        stopped.dropped_frames
                    );
                }
                let captured = stopped.sink.finish();
                self.return_vad(captured.vad);
                self.last_input_silent
                    .store(captured.input_silent, Ordering::Release);
                self.last_heard_speech
                    .store(captured.heard_speech, Ordering::Release);
                *self.last_timeline.lock().unwrap() = captured.timeline;
                log_arrival_gaps(&captured.arrival_gaps, captured.received);
                *self.last_arrival_gaps.lock().unwrap() = captured.arrival_gaps;
                captured.samples
            }
            Err(e) => {
                // The recording and its detector are lost with the sink.
                error!("Failed to stop recording: {e}");
                self.last_input_silent.store(false, Ordering::Release);
                self.last_heard_speech.store(false, Ordering::Release);
                *self.last_timeline.lock().unwrap() = Default::default();
                self.last_arrival_gaps.lock().unwrap().clear();
                *self.last_fault.lock().unwrap() = Some(RecordingFault::StopFailed);
                if e.kind() != ErrorKind::NotRecording {
                    microphone.failed.store(true, Ordering::Release);
                }
                *self.vad.lock().unwrap() = VadSlot::Unloaded;
                Vec::new()
            }
        }
    }

    /* ---------- mode switching --------------------------------------------- */

    pub fn update_mode(&self, new_mode: MicrophoneMode) -> Result<(), anyhow::Error> {
        let cur_mode = self.mode.lock().unwrap().clone();

        match (cur_mode, &new_mode) {
            (MicrophoneMode::AlwaysOn, MicrophoneMode::OnDemand) => {
                if matches!(*self.state.lock().unwrap(), RecordingState::Idle) {
                    self.close_generation.fetch_add(1, Ordering::SeqCst);
                    self.stop_microphone_stream();
                }
            }
            (MicrophoneMode::OnDemand, MicrophoneMode::AlwaysOn) => {
                self.close_generation.fetch_add(1, Ordering::SeqCst);
                self.start_microphone_stream()?;
            }
            _ => {}
        }

        *self.mode.lock().unwrap() = new_mode;
        Ok(())
    }

    /* ---------- recording --------------------------------------------------- */

    /// The one place `state` is written. Derives `recording_active` (the
    /// lock-free mirror read by `is_recording()`) from the new value itself,
    /// so the two can never drift: a new `RecordingState` variant only needs
    /// its active-set membership decided here, once.
    fn set_state(&self, guard: &mut RecordingState, new_state: RecordingState) {
        // DanyWhere: a recording that ends leaves its profile's values
        // behind; the stored settings apply again.
        if matches!(new_state, RecordingState::Idle) {
            *self.recording_values.lock().unwrap() = None;
            // DanyWhere: however the recording ended, its raised level
            // goes back; nothing when none was raised.
            self.level.put_back();
        }
        *guard = new_state;
        self.recording_active.store(
            matches!(
                *guard,
                RecordingState::Recording { .. } | RecordingState::Stopping
            ),
            Ordering::SeqCst,
        );
    }

    /// Starts recording for `binding_id`. DanyWhere: `values` are those of
    /// the dictation's own profile, if it has one (`app_profiles`): its
    /// microphone and its switch for muting apply until the recording ends.
    pub fn try_start_recording(
        &self,
        binding_id: &str,
        vad_policy: VadPolicy,
        values: Option<ProfileValues>,
    ) -> Result<RecordingReadiness, anyhow::Error> {
        let mut state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Idle) {
            return Err(anyhow::anyhow!("Already recording"));
        }
        // DanyWhere: before the stream opens, which picks the microphone.
        *self.recording_values.lock().unwrap() = values;
        let started = self.start_recording_locked(&mut state, binding_id, vad_policy);
        if started.is_err() {
            *self.recording_values.lock().unwrap() = None;
        }
        started
    }

    /// [`try_start_recording`](Self::try_start_recording) with `state`
    /// locked and idle.
    fn start_recording_locked(
        &self,
        state: &mut std::sync::MutexGuard<'_, RecordingState>,
        binding_id: &str,
        vad_policy: VadPolicy,
    ) -> Result<RecordingReadiness, anyhow::Error> {
        // Cancel any pending lazy close (no-op in always-on mode, where
        // closes are never scheduled).
        self.close_generation.fetch_add(1, Ordering::SeqCst);

        // A recorder can fail just before this start, ahead of its failure
        // handler; the start then reports it. Reopen and try once more.
        let mut reopened = false;
        loop {
            // Opens the stream in on-demand mode. In always-on mode the stream
            // is normally already open and this is a cheap aliveness check —
            // but if the recorder failed (device disconnect), it rebuilds the
            // stream instead of leaving every subsequent start wedged.
            if let Err(e) = self.start_microphone_stream() {
                error!("Failed to open microphone stream: {e}");
                return Err(e);
            }

            let (ready_tx, receiver) = mpsc::channel();
            let sink = CaptureSink::new(
                self.lend_vad()?,
                vad_policy,
                Arc::clone(&self.host.on_levels),
                Arc::clone(&self.on_audio),
                ready_tx,
            );

            let recorder = self.recorder.lock().unwrap();
            let Some(microphone) = recorder.as_ref() else {
                self.return_vad(sink.into_vad());
                return Err(anyhow::anyhow!("Recorder not available"));
            };
            // DanyWhere: what cuts this recording for a spoken instruction.
            let sections = sink.sections();
            match microphone.recorder.start(sink) {
                Ok(()) => {
                    let generation = self.capture_generation.fetch_add(1, Ordering::AcqRel) + 1;
                    *self.sections.lock().unwrap() = Some(sections);
                    *self.is_recording.lock().unwrap() = true;
                    self.set_state(
                        state,
                        RecordingState::Recording {
                            binding_id: binding_id.to_string(),
                        },
                    );
                    debug!("Recording requested for binding {binding_id}");
                    return Ok(RecordingReadiness::new(receiver, generation));
                }
                Err(StartError { error, sink }) => {
                    self.return_vad(sink.into_vad());
                    if reopened || error.kind() == ErrorKind::AlreadyRecording {
                        return Err(anyhow::Error::new(error).context("Failed to start recorder"));
                    }
                    warn!("Microphone failed before this recording ({error}); reopening");
                    microphone.failed.store(true, Ordering::Release);
                    reopened = true;
                }
            }
        }
    }

    /// The stored microphone choice changed (`set_selected_microphone`
    /// stores it first): a warm stream is opened again with it. DanyWhere:
    /// while a recording runs, it goes on with its microphone and the
    /// choice applies once it ends: the next start finds the stream opened
    /// for another microphone (`opened_for`) and opens the new one. Closing
    /// the stream under the recording lost all of it (review of 2026-12-05,
    /// finding 13). Not refused as a channel change is: the user who picks
    /// another microphone while the level stays flat wants that one, and
    /// the choice is stored already.
    pub fn update_selected_device(&self) -> Result<(), anyhow::Error> {
        // Under the state lock, so a start or stop can't run in between.
        let state = self.state.lock().unwrap();
        self.invalidate_device_cache();
        if !matches!(*state, RecordingState::Idle) {
            info!("Microphone changed while recording; it applies to the next recording");
            return Ok(());
        }
        let was_open = *self.is_open.lock().unwrap();
        if was_open {
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            self.stop_microphone_stream();
            self.start_microphone_stream()?;
        }
        drop(state);
        Ok(())
    }

    pub fn update_selected_channel(
        &self,
        selected_channel: Option<u16>,
    ) -> Result<(), anyhow::Error> {
        // Serialize against recording start/stop. Restarting an active capture
        // would discard its samples and leave the manager's recording state out
        // of sync with the new recorder.
        let state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Idle) {
            return Err(anyhow::anyhow!(
                "Cannot change the input channel while recording"
            ));
        }

        let was_open = *self.is_open.lock().unwrap();
        if was_open {
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            self.stop_microphone_stream();
        }
        let previous_channel = std::mem::replace(
            &mut *self.selected_channel.lock().unwrap(),
            selected_channel,
        );
        if was_open {
            if let Err(error) = self.start_microphone_stream() {
                *self.selected_channel.lock().unwrap() = previous_channel;
                return Err(error);
            }
        }
        drop(state);
        Ok(())
    }

    /// Takes effect on the next open, so a warm stream is reopened.
    pub fn update_airpods_mode(&self, enabled: bool) -> Result<(), anyhow::Error> {
        let state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Idle) {
            return Err(anyhow::anyhow!(
                "Cannot change AirPods mode while recording"
            ));
        }

        let was_open = *self.is_open.lock().unwrap();
        if was_open {
            self.close_generation.fetch_add(1, Ordering::SeqCst);
            self.stop_microphone_stream();
        }
        let previous = self.airpods_mode.swap(enabled, Ordering::AcqRel);
        if was_open {
            if let Err(error) = self.start_microphone_stream() {
                self.airpods_mode.store(previous, Ordering::Release);
                return Err(error);
            }
        }
        drop(state);
        Ok(())
    }

    /// Invalidate pending first-sample UI and audio-feedback work immediately.
    /// Called at the beginning of stop, before the slower capture drain starts.
    pub fn invalidate_recording_readiness(&self) {
        self.capture_generation.fetch_add(1, Ordering::AcqRel);
    }

    pub fn is_recording_readiness_current(&self, generation: u64) -> bool {
        self.capture_generation.load(Ordering::Acquire) == generation
    }

    /// DanyWhere: the start sound of the recording that runs, as its cues
    /// noted it; [`StartSound::NotPlayed`] for none noted for it.
    pub fn start_sound(&self) -> StartSound {
        let noted = *self.start_sound.lock().unwrap();
        match noted {
            (generation, sound) if self.is_recording_readiness_current(generation) => sound,
            _ => StartSound::NotPlayed,
        }
    }

    pub fn cancel_generation(&self) -> u64 {
        self.cancel_generation.load(Ordering::Acquire)
    }

    /// Whether the last stopped recording's device sent only digital silence.
    pub fn last_input_silent(&self) -> bool {
        self.last_input_silent.load(Ordering::Acquire)
    }

    /// DanyWhere: whether the detector heard a voice in the last stopped
    /// recording, its last section after a cut (`RecordedSection::speech`).
    pub fn last_heard_speech(&self) -> bool {
        self.last_heard_speech.load(Ordering::Acquire)
    }

    /// DanyWhere: when how many samples of the recording `stop_recording`
    /// handed over last were kept, so that a text piece's press finds its
    /// place in them (`danywhere_core::piece_cuts`). Read right after
    /// the stop, as `last_input_silent` is.
    pub fn last_timeline(&self) -> danywhere_core::piece_cuts::Timeline {
        self.last_timeline.lock().unwrap().clone()
    }

    /// DanyWhere: where the recording `stop_recording` handed over last is
    /// missing audio the platform lost before the recorder got it, and how
    /// much (`arrival_gaps`). Read right after the stop, as
    /// `last_input_silent` is.
    pub fn last_arrival_gaps(&self) -> Vec<ArrivalGap> {
        self.last_arrival_gaps.lock().unwrap().clone()
    }

    /// DanyWhere: how the last stopped recording broke off before it was
    /// stopped: the microphone failed (the audio before it is kept), or the
    /// stop failed (the audio is lost); `None`: it ended as asked. Without
    /// it, either looks like a recording in which nothing was said (review
    /// of 2026-12-05, finding 13).
    pub fn last_recording_fault(&self) -> Option<RecordingFault> {
        *self.last_fault.lock().unwrap()
    }

    pub fn was_cancelled_since(&self, generation: u64) -> bool {
        self.cancel_generation.load(Ordering::Acquire) != generation
    }

    pub fn stop_recording(&self, binding_id: &str, cancel_generation: u64) -> Option<Vec<f32>> {
        self.invalidate_recording_readiness();
        let mut state = self.state.lock().unwrap();

        match *state {
            RecordingState::Recording {
                binding_id: ref active,
            } if active == binding_id => {
                self.set_state(&mut state, RecordingState::Stopping);
                self.sections.lock().unwrap().take();
                drop(state);

                // Optionally keep recording for a bit longer to capture trailing audio.
                // This is only the explicit user setting; streaming VAD must not add
                // hidden post-release capture time.
                let settings = (self.host.settings)();
                let buffer_ms = settings.extra_recording_buffer_ms;
                if buffer_ms > 0 {
                    debug!(
                        "Extra recording buffer: sleeping {}ms before stopping",
                        buffer_ms
                    );
                    let started = Instant::now();
                    let buffer = Duration::from_millis(buffer_ms);
                    while started.elapsed() < buffer {
                        if self.was_cancelled_since(cancel_generation) {
                            debug!("Recording stop cancelled during extra buffer");
                            break;
                        }
                        let remaining = buffer.saturating_sub(started.elapsed());
                        std::thread::sleep(remaining.min(Duration::from_millis(25)));
                    }
                }

                let samples = match self.recorder.lock().unwrap().as_ref() {
                    Some(microphone) => self.collect_recording(microphone),
                    None => {
                        error!("Recorder not available");
                        self.last_input_silent.store(false, Ordering::Release);
                        self.last_heard_speech.store(false, Ordering::Release);
                        *self.last_fault.lock().unwrap() = Some(RecordingFault::StopFailed);
                        Vec::new()
                    }
                };

                *self.is_recording.lock().unwrap() = false;
                self.set_state(&mut self.state.lock().unwrap(), RecordingState::Idle);

                // In on-demand mode, close the mic (lazily if the setting is enabled)
                if matches!(*self.mode.lock().unwrap(), MicrophoneMode::OnDemand) {
                    if (self.host.settings)().lazy_stream_close {
                        self.schedule_lazy_close();
                    } else {
                        self.stop_microphone_stream();
                    }
                }

                if self.was_cancelled_since(cancel_generation) {
                    debug!("Recording stop cancelled; discarding captured samples");
                    return None;
                }

                Some(padded_if_short(samples))
            }
            _ => None,
        }
    }
    /// DanyWhere: cuts the recording of `binding_id` in two while the
    /// microphone runs, for the spoken instruction: hands over the first
    /// section (padded like a short recording at `stop_recording`) and goes
    /// on recording into a second one, which `stop_recording` returns. No
    /// stop sound, no change to the output's mute, no gap: the cut is made
    /// in the sink between two frames, so every sample lands in exactly one
    /// section. From the cut on, frames no longer go to the live stream.
    /// `None`: no recording of `binding_id` runs, or it was cut already.
    ///
    /// A cut in the sink rather than a stop and a new start of the
    /// recorder: between `stop` and `start` handy-recorder pauses the
    /// stream and discards what arrives while idle, and it pads the last
    /// chunk of a stop with zeros, so the start of the instruction would be
    /// lost.
    pub fn split_recording(&self, binding_id: &str) -> Option<RecordedSection> {
        // Under the state lock, so a stop or cancel can't run meanwhile.
        let state = self.state.lock().unwrap();
        if !matches!(&*state, RecordingState::Recording { binding_id: active } if active == binding_id)
        {
            return None;
        }
        let sections = self.sections.lock().unwrap().clone()?;
        let first = sections.split()?;
        drop(state);
        debug!(
            "Recording for binding {binding_id} cut while recording: {} samples before the cut",
            first.samples.len()
        );
        Some(RecordedSection {
            samples: padded_if_short(first.samples),
            input_silent: first.input_silent,
            speech: first.heard_speech,
            timeline: first.timeline,
        })
    }

    /// DanyWhere: ends the recording that runs, whichever, and hands over
    /// its audio, for the app's end (`dictation_flow::at_exit`): without the
    /// extra time after a stop, and without closing the microphone, which
    /// the process's end does. After a cut, the section since it. `None`:
    /// none runs, or its stop is under way.
    pub fn take_at_exit(&self) -> Option<Vec<f32>> {
        self.invalidate_recording_readiness();
        let mut state = self.state.lock().unwrap();
        if !matches!(*state, RecordingState::Recording { .. }) {
            return None;
        }
        self.set_state(&mut state, RecordingState::Stopping);
        self.sections.lock().unwrap().take();
        drop(state);
        let samples = self
            .recorder
            .lock()
            .unwrap()
            .as_ref()
            .map(|microphone| self.collect_recording(microphone))
            .unwrap_or_default();
        *self.is_recording.lock().unwrap() = false;
        self.set_state(&mut self.state.lock().unwrap(), RecordingState::Idle);
        Some(padded_if_short(samples))
    }

    pub fn is_recording(&self) -> bool {
        // Lock-free: mirrors the `state` {Recording, Stopping} membership via
        // an atomic maintained by `set_state()`. Polled from the webview/main
        // thread, so it MUST NOT take the `state` mutex (a worker can hold it
        // across a slow CoreAudio open/close → main-thread deadlock / UI
        // freeze).
        self.recording_active.load(Ordering::SeqCst)
    }

    /// Cancel any ongoing recording without returning audio samples
    pub fn cancel_recording(&self) {
        self.invalidate_recording_readiness();
        self.cancel_generation.fetch_add(1, Ordering::AcqRel);
        let mut state = self.state.lock().unwrap();

        match *state {
            RecordingState::Recording { .. } => {
                self.set_state(&mut state, RecordingState::Idle);
                self.sections.lock().unwrap().take();
                drop(state);

                if let Some(microphone) = self.recorder.lock().unwrap().as_ref() {
                    let _ = self.collect_recording(microphone); // Discard the result
                }

                *self.is_recording.lock().unwrap() = false;

                // In on-demand mode, close the mic (lazily if the setting is enabled)
                if matches!(*self.mode.lock().unwrap(), MicrophoneMode::OnDemand) {
                    if (self.host.settings)().lazy_stream_close {
                        self.schedule_lazy_close();
                    } else {
                        self.stop_microphone_stream();
                    }
                }
            }
            RecordingState::Stopping => {
                debug!("Cancellation requested while recording is stopping");
            }
            RecordingState::Idle => {}
        }
    }
}

/// The core's microphone port of a dictation's start
/// (`dictation_start::Microphone`): the recorder itself. Moved here from the
/// app's `app_ports::dictation_start` with the recorder (strand A2), since
/// only the crate that owns the type may implement the core's trait for it.
impl danywhere_core::dictation_start::Microphone for AudioRecordingManager {
    fn preload_vad_in_background(&self) {
        // A clone shares every piece of state with this manager.
        let rm = self.clone();
        std::thread::spawn(move || {
            if let Err(e) = rm.preload_vad() {
                debug!("VAD pre-load failed: {}", e);
            }
        });
    }

    fn try_start(
        &self,
        binding_id: &str,
        vad_policy: VadPolicy,
        own_values: Option<ProfileValues>,
    ) -> Result<RecordingReadiness, danywhere_core::dictation_start::MicrophoneFailure> {
        self.try_start_recording(binding_id, vad_policy, own_values)
            .map_err(|e| danywhere_core::dictation_start::MicrophoneFailure {
                code: recording_notice_code(&e),
                detail: format!("{e:#}"),
                origin: Some(recording_failure_origin(&e)),
            })
    }

    fn readiness_current(&self, generation: u64) -> bool {
        self.is_recording_readiness_current(generation)
    }

    fn is_recording(&self) -> bool {
        AudioRecordingManager::is_recording(self)
    }

    fn raise_input_level(&self, generation: u64) {
        AudioRecordingManager::raise_input_level(self, generation)
    }

    fn note_start_sound(&self, generation: u64, sound: StartSound) {
        let mut noted = self.start_sound.lock().unwrap();
        if self.is_recording_readiness_current(generation) {
            *noted = (generation, sound);
        }
    }
}

/// DanyWhere: a manager over handy-recorder's fake microphone, for the tests
/// here and those of the start of a dictation (`dictation_start`).
#[cfg(any(test, feature = "test-support"))]
pub mod fake_microphone;

#[cfg(test)]
mod tests;
// DanyWhere: when the voice detection opens for a recorded sentence.
#[cfg(test)]
mod voice_onset_probe;
