//! DanyWhere: what a hold shortcut's tapped key leaves of the audio its
//! secret start recorded. On macOS with handy-keys a hold shortcut that
//! types (Space, say) starts secretly at its press: the microphone opens,
//! nothing else happens (`dictation_start::start_secretly`). A tap drops it
//! (`dictation_start::discard_secret_start`, then
//! `AudioRecordingManager::cancel_recording`, as the app's
//! `coordinator_effects::AppEffects::drop_secret_silently` does).
//!
//! These tests play that with the real recorder over the fake microphone,
//! its frames handed to this manager's stream router as in the app
//! (`lib.rs`: `AudioRecordingManager::new(transcription_manager.stream_router(), …)`),
//! and a live preview beside the model that counts every sample it gets,
//! the way out to a model here or on a server while the recording runs.
//! They hold that the tapped audio reaches no port that leads outward
//! (model load, server ask, stream, preview, warm-up of post-processing),
//! no file in the data folder, and not the next dictation.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use danywhere_audio::recorder::fake_microphone::{self, FakeMic};
use danywhere_audio::recorder::AudioRecordingManager;
use danywhere_core::app_profiles::{OverlayProfile, StartChoice};
use danywhere_core::delivery::InputSourceHold;
use danywhere_core::dictation_start::{
    discard_secret_start, start_dictation, start_secretly, Microphone, ProfileStart, StartModel,
    StartNotice, StartOutcome, StartOverlay, StartPorts, StartProfile, StartReport, StartSession,
};
use danywhere_core::insertion::testing::{inserted, FakeInputMethod};
use danywhere_core::insertion::InputMethod;
use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::server_dictation::ServerNeeded;
use danywhere_core::settings::{AppSettings, OverlayStyle};

use super::testing::manager_with_preview;
use super::TranscriptionManager;

/// None of the catalog's models, so nothing says it streams: the preview's
/// model shows the words beside it.
const MODEL: &str = "a-model-that-does-not-stream";
const START: &str = "start_key:start";
const HOLD_NO_SPACE: &str = "hold_key:hold_no_space";

/// What the start asked of the app, in order. Every entry but the profile's
/// begin and end leads outward or shows.
type Log = Arc<Mutex<Vec<&'static str>>>;

fn note(log: &Log, what: &'static str) {
    log.lock().unwrap().push(what);
}

/// The app's start ports over the real transcription manager, as
/// `app_ports::dictation_start::AppStart` and `AppReport` do it, each
/// call noted.
struct App {
    log: Log,
    settings: AppSettings,
    tm: Arc<TranscriptionManager>,
}

impl StartProfile for App {
    fn begin(&self) -> ProfileStart {
        note(&self.log, "profile begun");
        ProfileStart::new(
            &self.settings,
            StartChoice {
                own: None,
                shown: None,
            },
        )
    }
    fn end(&self) {
        note(&self.log, "profile ended");
    }
}

impl StartModel for App {
    fn before_checks(&self) {
        // The app asks a Sharplight server's link here (`chosen_server::about_to_use`).
        note(&self.log, "server asked");
        self.tm.dictation_begins();
    }
    fn initiate_load(&self, _model: &str) -> bool {
        note(&self.log, "model load");
        false
    }
    fn loaded(&self) -> Option<String> {
        Some(MODEL.to_string())
    }
    fn files(&self, _model: &str) -> Result<(), String> {
        Ok(())
    }
    fn through_server(&self, _model: &str) -> Option<Result<(), ServerNeeded>> {
        note(&self.log, "server offer read");
        None
    }
    fn streams(&self, _model: &str) -> bool {
        false
    }
    fn previews_beside_model(&self, settings: &AppSettings) -> bool {
        self.tm.previews_beside_model(settings)
    }
    fn start_stream(&self, settings: &AppSettings) {
        note(&self.log, "stream started");
        self.tm.start_stream(settings.clone());
    }
    fn cancel_stream(&self) {
        note(&self.log, "stream cancelled");
        self.tm.cancel_stream();
    }
}

impl StartSession for App {
    fn begin(&self) {
        note(&self.log, "session begun");
    }
    fn prime_title_query(&self, _settings: &AppSettings) {
        note(&self.log, "window title asked");
    }
    fn warm_up(&self, _settings: &AppSettings, _post_process: bool) {
        note(&self.log, "post-processing warmed up");
    }
    fn input_method(&self) -> Arc<dyn InputMethod> {
        Arc::new(FakeInputMethod::new(false, inserted(), |_| {}))
    }
    fn keep_input_source(&self, _hold: InputSourceHold) {
        note(&self.log, "input source kept");
    }
    fn read_selection(&self, _settings: &AppSettings, _sends: bool) {
        note(&self.log, "selection read");
    }
}

struct Report(Log);

impl StartReport for Report {
    fn profile(
        &self,
        _settings: &AppSettings,
        _shown: Option<OverlayProfile>,
        _run: danywhere_core::server_sign::SignRun<'_>,
    ) {
        note(&self.0, "overlay profile");
    }
    fn context_bubble(&self, _sends: bool) {
        note(&self.0, "overlay bubble");
    }
    fn collected_context(&self, _goes: bool) {
        note(&self.0, "overlay paperclip");
    }
    fn overlay(&self, _overlay: StartOverlay) {
        note(&self.0, "overlay shown");
    }
    fn ready(&self) {
        note(&self.0, "ready");
    }
    fn start_sound(&self, _settings: &AppSettings) -> bool {
        note(&self.0, "start sound");
        false
    }
    fn mute(&self) {
        note(&self.0, "muted");
    }
    fn unmute(&self) {
        note(&self.0, "unmuted");
    }
    fn lift_mute(&self) {}
    fn put_mute_back(&self) {}
    fn notice(&self, _notice: StartNotice) {
        note(&self.0, "notice");
    }
}

/// A German dictation with the live overlay and the preview's model
/// beside [`MODEL`], VAD off so a recording keeps every sample.
fn settings() -> AppSettings {
    let mut settings = danywhere_core::end_keys::with_builtin_ends(fake_microphone::settings());
    settings.selected_model = MODEL.to_string();
    settings.vad_enabled = false;
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_language = "de-DE".to_string();
    settings.long_form_chunking = false;
    settings.live_preview_beside_model = true;
    settings
}

/// Everything of one test: the transcription manager with its preview,
/// the recorder whose frames go to its stream router, and the ports.
struct Bench {
    _data: tempfile::TempDir,
    data: std::path::PathBuf,
    preview: RecordingPreview,
    tm: Arc<TranscriptionManager>,
    mic: FakeMic,
    rm: Arc<AudioRecordingManager>,
    /// The frames the recorder handed to the live port, the router.
    frames_to_router: Arc<AtomicUsize>,
    app: App,
    report: Arc<Report>,
}

impl Bench {
    fn new() -> Self {
        let data = tempfile::tempdir().expect("a data folder");
        let preview = RecordingPreview::default();
        let (tm, _fakes) = manager_with_preview(data.path(), Some(Arc::new(preview.clone())));
        let tm = Arc::new(tm);
        let mic = fake_microphone::mic();
        let router = tm.stream_router();
        let frames_to_router = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&frames_to_router);
        let rm = AudioRecordingManager::with_host(
            fake_microphone::host(&mic, settings()),
            Arc::new(move |frame: &[f32]| {
                counted.fetch_add(frame.len(), Ordering::SeqCst);
                use danywhere_core::audio_stream::LiveFrames;
                router.feed(frame);
            }),
        )
        .expect("a manager over the fake microphone");
        let log = Log::default();
        Self {
            data: data.path().to_path_buf(),
            _data: data,
            preview,
            tm: Arc::clone(&tm),
            mic,
            rm: Arc::new(rm),
            frames_to_router,
            app: App {
                log: Arc::clone(&log),
                settings: settings(),
                tm,
            },
            report: Arc::new(Report(log)),
        }
    }

    fn ports(&self) -> StartPorts<'_> {
        StartPorts {
            profile: &self.app,
            model: &self.app,
            microphone: Arc::clone(&self.rm) as Arc<dyn Microphone>,
            report: Arc::clone(&self.report) as Arc<dyn StartReport>,
            session: &self.app,
        }
    }

    fn log(&self) -> Vec<&'static str> {
        self.app.log.lock().unwrap().clone()
    }

    /// Every file and folder under the data folder.
    fn files(&self) -> Vec<std::path::PathBuf> {
        fn walk(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    found.push(path.clone());
                    if path.is_dir() {
                        walk(&path, found);
                    }
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.data, &mut found);
        found.sort();
        found
    }

    /// The tap: what `AppEffects::drop_secret_silently` does, the audio
    /// thread's part played as `fake_microphone::stop` plays it.
    fn tap(&self, secret: danywhere_core::dictation_start::SecretStart) {
        discard_secret_start(secret, &self.ports());
        let stopped = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stopped.load(Ordering::Acquire) {
                    self.mic.push(&[]);
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            self.rm.cancel_recording();
            stopped.store(true, Ordering::Release);
        });
    }
}

/// Audio of the tap, told apart from [`fake_microphone::speech`] by every
/// sample: those lie on a grid of thousandths, these between.
fn tapped_audio(len: usize) -> Vec<f32> {
    (0..len)
        .map(|i| (i % 700) as f32 / 1000.0 - 0.3497)
        .collect()
}

/// Waits until `done`, two seconds at most; whether it came.
fn wait_until(done: impl Fn() -> bool) -> bool {
    let limit = Instant::now() + Duration::from_secs(2);
    while !done() {
        if Instant::now() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

#[test]
fn a_tapped_hold_key_s_audio_reaches_no_model_server_preview_or_file() {
    let bench = Bench::new();
    // The bench is as the app's: a dictation of these settings is
    // previewed beside its model, so a stream begun would show its audio.
    assert!(bench.tm.previews_beside_model(&settings()));
    let files_before = bench.files();

    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    assert!(
        bench.mic.is_streaming(),
        "the microphone is on at the press"
    );
    // 300 ms of somebody speaking while the key goes down and up.
    fake_microphone::play(&bench.mic, &tapped_audio(4_800));
    bench.tap(secret);

    assert!(
        bench.frames_to_router.load(Ordering::SeqCst) > 0,
        "the recorder heard the tap and handed its frames to the router"
    );
    assert_eq!(
        bench.log(),
        vec!["profile begun", "profile ended"],
        "nothing but the profile: no server asked, no model loaded, no \
         stream, no warm-up, nothing shown"
    );
    assert_eq!(bench.preview.samples(), 0, "the preview got no sample");
    assert!(
        bench.preview.languages().is_empty(),
        "no preview stream was begun"
    );
    assert!(!bench.tm.is_streaming(), "no stream runs");
    assert!(!bench.rm.is_recording(), "the recording is gone");
    assert!(!bench.mic.is_streaming(), "the microphone is off again");
    assert_eq!(bench.files(), files_before, "no file was written");
    assert!(
        bench.tm.audio_sent().is_none(),
        "no audio counts as sent to a server"
    );
}

#[test]
fn a_tapped_hold_key_s_audio_never_reaches_the_next_dictation() {
    let bench = Bench::new();
    let secret = start_secretly(HOLD_NO_SPACE, &bench.ports(), true);
    fake_microphone::play(&bench.mic, &tapped_audio(4_800));
    bench.tap(secret);

    // The next dictation, by the start shortcut.
    let outcome = start_dictation(START, &bench.ports());
    assert!(
        wait_until(|| bench.preview.languages().len() == 1),
        "the next dictation's preview begins"
    );
    let speech = fake_microphone::speech(16_000);
    fake_microphone::play(&bench.mic, &speech);
    match outcome {
        StartOutcome::Recording(cues) => cues.join().expect("the cues' thread"),
        other => panic!("expected a recording, got {other:?}"),
    }
    let recorded = fake_microphone::stop(&bench.rm, &bench.mic, START).expect("its samples");
    assert!(
        wait_until(|| bench.preview.samples() == speech.len()),
        "the preview gets the next dictation's samples, and only those: {} of {}",
        bench.preview.samples(),
        speech.len()
    );
    bench.tm.cancel_stream();
    assert_eq!(
        recorded, speech,
        "the next recording holds what was said in it, nothing of the tap"
    );
}
