//! DanyWhere: a hold shortcut's press played into a manager whose live
//! preview runs in a server, for the tests that count what the server is
//! handed: the recorder's frames from the press on, a frame every 32 ms of
//! audio (a microphone open at once, the worst case), through the manager's
//! router as the recorder hands them out; and the coordinator with a runner
//! that does to the manager what the app's does
//! (`coordinator_effects::AppEffects`: the start begins the stream, a
//! discard cancels it, the hold time lets the audio go).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use danywhere_core::audio_stream::LiveFrames;
use danywhere_core::end_keys::{EndChoice, EndKey};
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::events::CoreEvent;
use danywhere_core::live_preview::testing::RecordingPreview;
use danywhere_core::live_preview::PreviewEngine;
use danywhere_core::profiles::ProfileValues;
use danywhere_core::recognition::testing::RecordingRuns;
use danywhere_core::settings::{
    AppSettings, KeyboardImplementation, OverlayStyle, PostProcessMode,
};
use danywhere_core::speech_engine::SpeechEngine;
use danywhere_core::speech_server::{PreviewThroughServer, ServerLink, ServerRecognition};
use danywhere_core::transcription_coordinator::{
    Cancelling, DecidedBy, DictationPhase, EffectRunner, RecordingPhase, TranscriptionCoordinator,
};
use danywhere_core::workflow::{make, Kept};

use super::testing::manager_previewed_and_transcribed_by;
use super::TranscriptionManager;

/// One frame as the recorder hands them out: 32 ms at 16 kHz.
pub(crate) const FRAME: usize = 512;
/// How long a frame takes to record.
pub(crate) const FRAME_TIME: Duration = Duration::from_millis(32);
/// The factory's hold time.
pub(crate) const HOLD_TIME: Duration = Duration::from_millis(300);
/// Released just before the hold time.
pub(crate) const TOO_SHORT: Duration = Duration::from_millis(290);
/// How long whatever these tests wait for may take, however busy the
/// machine: only a failing test waits that long.
pub(crate) const SOON: Duration = Duration::from_secs(30);
/// The coordinator's grace after a release (`RELEASE_GRACE`).
pub(crate) const GRACE: Duration = Duration::from_millis(50);
/// The hold shortcut, alone on its combination.
pub(crate) const HOLD_KEY: &str = "hold_key:hold_alone";
const HOLD_COMBINATION: &str = "ctrl+alt+space";
/// The user's key that goes on to the instruction, and one that ends.
const INSTRUCTION_KEY: &str = "tab";
const END_KEY: &str = "return";

/// The `k`-th frame of a recording (from 1): every sample the same value,
/// another one per frame, so that a server's samples tell the frames
/// apart and in which order they came.
pub(crate) fn frame(k: u32) -> [f32; FRAME] {
    [k as f32 / 1000.0; FRAME]
}

/// A dictation whose live overlay shows the preview's words beside a model
/// that doesn't stream, in German: Parakeet Ultra, which the tests' servers
/// offer for whole recordings, so the recording goes to them anyway.
pub(crate) fn previewed() -> AppSettings {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.selected_model = danywhere_core::catalog::app_model_id("parakeet-ultra")
        .expect("a model of the catalog")
        .to_string();
    settings.overlay_style = OverlayStyle::Live;
    settings.selected_language = "de-DE".to_string();
    settings.long_form_chunking = false;
    settings.live_preview_beside_model = true;
    settings
}

/// A manager whose preview runs in the server `server` behind `link`, which
/// transcribes its recordings too, and on this computer (`own`) where that
/// server shows no words.
pub(crate) fn manager_previewed_in(
    server: Arc<dyn SpeechEngine>,
    link: Arc<dyn ServerLink>,
    own: RecordingPreview,
) -> Previewed {
    let data = tempfile::tempdir().unwrap();
    let runs = RecordingRuns::default();
    let recognition = Arc::new(ServerRecognition::new(
        Arc::new(runs.clone()),
        Arc::clone(&link),
    ));
    let preview: Arc<dyn PreviewEngine> =
        Arc::new(PreviewThroughServer::new(server, link, Arc::new(own)));
    let (manager, fakes) = manager_previewed_and_transcribed_by(data.path(), recognition, preview);
    Previewed {
        _data: data,
        manager,
        events: fakes.events,
        runs,
    }
}

/// A manager of [`manager_previewed_in`] and what it told the overlay.
pub(crate) struct Previewed {
    _data: tempfile::TempDir,
    pub manager: TranscriptionManager,
    pub events: Arc<RecordingSink>,
    /// The runs that write its texts, each with the samples it got.
    pub runs: RecordingRuns,
}

impl Previewed {
    /// Waits until the overlay shows words of the preview, [`SOON`] at
    /// most; when it first did.
    pub(crate) fn first_words(&self) -> Option<Instant> {
        let ends = Instant::now() + SOON;
        while Instant::now() < ends {
            let shown = self.events.take().into_iter().any(|event| {
                matches!(event, CoreEvent::StreamText { committed, tentative, .. }
                    if !committed.is_empty() || !tentative.is_empty())
            });
            if shown {
                return Some(Instant::now());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }
}

/// The recorder: hands the router a frame every 32 ms of audio from its
/// start on, until it is stopped; as a microphone records whether or not
/// its thread runs, every frame due by the stop is handed out, also by a
/// thread a busy machine ran late.
pub(crate) struct Recorder {
    /// When it was stopped.
    stop: Arc<Mutex<Option<Instant>>>,
    fed: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Starts recording into `manager`'s router, the first frame 32 ms
    /// after `pressed`.
    pub(crate) fn start(manager: &TranscriptionManager, pressed: Instant) -> Self {
        let router = manager.stream_router();
        let stop = Arc::new(Mutex::new(None::<Instant>));
        let fed = Arc::new(AtomicU32::new(0));
        let thread = {
            let stop = Arc::clone(&stop);
            let fed = Arc::clone(&fed);
            std::thread::spawn(move || {
                let mut k: u32 = 1;
                loop {
                    let due = pressed + FRAME_TIME * k;
                    if let Some(wait) = due.checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                    if stop.lock().unwrap().is_some_and(|stopped| due > stopped) {
                        return;
                    }
                    router.feed(&frame(k));
                    fed.store(k, Ordering::Release);
                    k += 1;
                }
            })
        };
        Self {
            stop,
            fed,
            thread: Some(thread),
        }
    }

    /// Stops it, as the recorder stops before the stream ends; how many
    /// frames it handed out.
    pub(crate) fn stop(mut self) -> u32 {
        self.stop.lock().unwrap().get_or_insert_with(Instant::now);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
        self.fed.load(Ordering::Acquire)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.lock().unwrap().get_or_insert_with(Instant::now);
    }
}

/// Plays a press of a hold shortcut alone into the manager without the
/// coordinator, as the app's start and discard do it: the stream begins
/// held back, frames come for `held` and the grace, then the recorder
/// stops and the stream is cancelled. How many milliseconds were
/// recorded.
pub(crate) fn press_too_short(manager: &TranscriptionManager) -> usize {
    let pressed = Instant::now();
    manager.hold_back_server_audio(true);
    manager.start_stream(previewed());
    let recorder = Recorder::start(manager, pressed);
    let ends = pressed + TOO_SHORT + GRACE;
    if let Some(wait) = ends.checked_duration_since(Instant::now()) {
        std::thread::sleep(wait);
    }
    let frames = recorder.stop();
    manager.cancel_stream();
    frames as usize * FRAME / 16
}

/// A dictation held for `held` through the manager as the app runs it:
/// held back (`held_back`) and let go at the hold time, or not held back
/// at all, then its live side ended as a dictation's end ends it. How
/// long that end took.
pub(crate) fn dictation_end_after(
    manager: &TranscriptionManager,
    held_back: bool,
    held: Duration,
) -> Duration {
    let pressed = Instant::now();
    manager.hold_back_server_audio(held_back);
    manager.start_stream(previewed());
    let recorder = Recorder::start(manager, pressed);
    if held_back {
        std::thread::sleep((pressed + HOLD_TIME).saturating_duration_since(Instant::now()));
        manager.let_server_audio_go();
    }
    std::thread::sleep((pressed + held).saturating_duration_since(Instant::now()));
    let frames = recorder.stop();
    let ends = Instant::now();
    let end = manager
        .finalize_live(frames as usize * FRAME)
        .expect("no cancel");
    drop(end);
    ends.elapsed()
}

/// What the app's runner does to the manager, and what came of it.
#[derive(Default)]
pub(crate) struct Did {
    pub started: u32,
    pub discarded: u32,
    pub stopped: u32,
    /// When the audio was let go, if it was.
    pub let_go_at: Option<Instant>,
    /// Frames the recorder handed out, once it stopped.
    pub frames: u32,
    /// Frames of the text section, once an instruction key cut it off.
    pub cut: Option<u32>,
    /// Frames handed out once the live preview had ended for the cut: a few
    /// may come between the two, as in the app.
    pub preview_ended: Option<u32>,
    /// Cancelled by a person.
    pub cancelled: u32,
}

/// The coordinator's runner, as the app's for a hold shortcut alone.
pub(crate) struct Keys {
    manager: TranscriptionManager,
    recorder: Option<Recorder>,
    did: Arc<Mutex<Did>>,
    /// When the key went down, for the recorder's first frame.
    pressed: Arc<Mutex<Instant>>,
    /// The workflow the hold shortcut makes, which the app always hands over.
    kept: Arc<Kept>,
    /// The recording is transcribed at its end, as the flow does.
    transcribes: bool,
    /// Whether the profile in front takes the instruction key.
    cuts: bool,
    /// The text section, being transcribed since the cut.
    text: Option<JoinHandle<()>>,
}

fn key(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        ..EndKey::default()
    }
}

/// The workflow of a hold shortcut alone.
fn hold_alone() -> Arc<Kept> {
    made_of(vec![key("hold_alone", HOLD_COMBINATION)], |_| {})
}

/// The workflow of a hold shortcut alone with the user's instruction and end
/// keys, whose edges come as Tauri's shortcuts tell them on every system:
/// nothing is held back from the app in front.
fn hold_with_the_user_s_keys() -> Arc<Kept> {
    made_of(vec![key("hold_alone", HOLD_COMBINATION)], |values| {
        values.post_process_mode = PostProcessMode::WithInstructionKey;
        values.end_keys = vec![key("space", "space"), key(END_KEY, END_KEY)];
        values.instruction_keys = vec![key(INSTRUCTION_KEY, INSTRUCTION_KEY)];
    })
}

fn made_of(hold_keys: Vec<EndKey>, more: impl FnOnce(&mut ProfileValues)) -> Arc<Kept> {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    let mut values = ProfileValues::from_settings(&settings);
    values.start_keys = Vec::new();
    values.end_keys = Vec::new();
    values.instruction_keys = Vec::new();
    values.hold_keys = hold_keys;
    more(&mut values);
    let hold_ms = HOLD_TIME.as_millis() as u64;
    let platform = danywhere_core::settings::system_platform();
    let kept = make(&values, hold_ms, platform, settings.keyboard_implementation);
    assert!(kept.runs);
    Arc::new(kept)
}

impl Keys {
    fn end_recording(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            let frames = recorder.stop();
            self.did.lock().unwrap().frames = frames;
        }
    }

    /// The text section's run, if one is at work, is over.
    fn text_section_ends(&mut self) {
        if let Some(text) = self.text.take() {
            text.join().expect("the text section");
        }
    }

    /// The recording as a whole, or its instruction after its text.
    fn transcribe(&mut self) {
        let (frames, cut) = {
            let did = self.did.lock().unwrap();
            (did.frames, did.cut)
        };
        self.text_section_ends();
        let text = match cut {
            Some(cut) => {
                let instruction = samples(cut + 1..=frames);
                self.manager.transcribe_batch(instruction, &previewed())
            }
            None => {
                let whole = samples(1..=frames);
                self.manager.transcribe_recording(whole, &previewed())
            }
        };
        text.expect("the recording's text");
    }
}

/// The recorder's `frames`, one after the other.
fn samples(frames: std::ops::RangeInclusive<u32>) -> Vec<f32> {
    frames.flat_map(frame).collect()
}

impl EffectRunner for Keys {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.manager.start_stream(previewed());
        let pressed = *self.pressed.lock().unwrap();
        self.recorder = Some(Recorder::start(&self.manager, pressed));
        self.did.lock().unwrap().started += 1;
        true
    }
    fn stop(&mut self, _binding_id: &str, _hotkey: &str, _end: &EndChoice) {
        // The flow ends the stream once the recorder stopped; the test
        // counts what its preview got before.
        self.end_recording();
        if self.transcribes {
            self.transcribe();
        }
        self.did.lock().unwrap().stopped += 1;
    }
    fn begin_instruction(&mut self, _: &str, _: &str, _: Instant) -> bool {
        // `dictation_flow::instruction::begin`: the text section is
        // transcribed at once, beside the recording that goes on.
        let Some(recorder) = self.recorder.as_ref().filter(|_| self.cuts) else {
            return false;
        };
        let fed = Arc::clone(&recorder.fed);
        // The microphone has recorded by now, however late a busy machine runs
        // the recorder's thread.
        while fed.load(Ordering::Acquire) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let frames = fed.load(Ordering::Acquire);
        self.did.lock().unwrap().cut = Some(frames);
        let (manager, did) = (self.manager.clone(), Arc::clone(&self.did));
        self.text = Some(std::thread::spawn(move || {
            let section = samples(1..=frames);
            manager
                .transcribe_text_section(section, &previewed())
                .expect("the text section");
            did.lock().unwrap().preview_ended = Some(fed.load(Ordering::Acquire));
        }));
        true
    }
    fn discard(&mut self, _binding_id: &str) {
        // `app_ports::cancel::clean_up`: the recorder first, then the
        // stream.
        self.end_recording();
        self.manager.cancel_stream();
        self.text_section_ends();
        self.did.lock().unwrap().discarded += 1;
    }
    fn hold_back_server_audio(&mut self, held_back: bool) {
        self.manager.hold_back_server_audio(held_back);
    }
    fn server_audio_may_go(&mut self) {
        self.manager.let_server_audio_go();
        self.did.lock().unwrap().let_go_at = Some(Instant::now());
    }
    fn phase(&mut self, _phase: RecordingPhase) {}
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, _cancelling: &Cancelling) {
        self.end_recording();
        self.manager.cancel_stream();
        self.text_section_ends();
        self.did.lock().unwrap().cancelled += 1;
    }
    fn roles(&mut self, binding_id: &str) -> danywhere_core::start_keys::Roles {
        danywhere_core::start_keys::Roles {
            hold: Some(binding_id.to_string()),
            ..Default::default()
        }
    }
    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(Arc::clone(&self.kept))
    }
}

/// The coordinator with the app's runner over `manager`.
pub(crate) struct Coordinated {
    pub coordinator: TranscriptionCoordinator,
    pub did: Arc<Mutex<Did>>,
    pressed: Arc<Mutex<Instant>>,
}

impl Coordinated {
    pub(crate) fn over(manager: &TranscriptionManager) -> Self {
        Self::over_keys(DecidedBy::chosen(), manager, hold_alone(), None)
    }

    /// [`Self::over`] with the user's instruction and end keys, `who`
    /// deciding; the recording is transcribed as the app's flow does it.
    /// `cuts`: whether the profile in front takes the instruction key.
    pub(crate) fn over_the_user_s_keys(
        who: DecidedBy,
        manager: &TranscriptionManager,
        cuts: bool,
    ) -> Self {
        manager
            .load_model(&previewed().selected_model)
            .expect("the dictation's model");
        let kept = who.while_it_decides(hold_with_the_user_s_keys);
        Self::over_keys(who, manager, kept, Some(cuts))
    }

    /// `cuts`: whether an instruction key cuts, where the recording is
    /// transcribed at its end.
    fn over_keys(
        who: DecidedBy,
        manager: &TranscriptionManager,
        kept: Arc<Kept>,
        cuts: Option<bool>,
    ) -> Self {
        let did = Arc::new(Mutex::new(Did::default()));
        let pressed = Arc::new(Mutex::new(Instant::now()));
        let runner = Keys {
            manager: manager.clone(),
            recorder: None,
            did: Arc::clone(&did),
            pressed: Arc::clone(&pressed),
            kept,
            transcribes: cuts.is_some(),
            cuts: cuts.unwrap_or_default(),
            text: None,
        };
        let coordinator = TranscriptionCoordinator::decided_by(who, runner);
        Self {
            coordinator,
            did,
            pressed,
        }
    }

    /// The hold shortcut goes down now; when.
    pub(crate) fn press(&self) -> Instant {
        let at = Instant::now();
        *self.pressed.lock().unwrap() = at;
        self.coordinator
            .send_input(HOLD_KEY, HOLD_COMBINATION, true, HOLD_TIME, at);
        at
    }

    /// The hold shortcut goes up at `pressed + held`. Before the hold time
    /// its release is sent at once, stamped then: it reaches the coordinator
    /// before the hold time, as these tests mean, however late a busy
    /// machine runs this thread (a release that arrives past its grace lets
    /// the audio go by design, A245, which
    /// `a_release_that_happened_before_the_hold_time_and_arrives_after_it_lets_nothing_go`
    /// holds within the grace). From the hold time on it is sent then.
    pub(crate) fn release(&self, pressed: Instant, held: Duration) {
        let at = pressed + held;
        if held >= HOLD_TIME {
            if let Some(wait) = at.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
        }
        self.coordinator
            .send_input(HOLD_KEY, HOLD_COMBINATION, false, HOLD_TIME, at);
    }

    /// The instruction key goes down or up at `pressed + at`.
    pub(crate) fn instruction_key(&self, pressed: Instant, at: Duration, is_down: bool) {
        let at = pressed + at;
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        self.coordinator.send_instruction_key(
            INSTRUCTION_KEY,
            INSTRUCTION_KEY,
            is_down,
            HOLD_TIME,
            at,
        );
    }

    /// The end shortcut goes down at `pressed + at`.
    pub(crate) fn end_key(&self, pressed: Instant, at: Duration) {
        let at = pressed + at;
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        self.coordinator
            .send_end_key(END_KEY, END_KEY, true, HOLD_TIME, at);
    }

    /// The hold shortcut, down since `pressed`, stays down until the hold
    /// time let the audio go, and goes up 1000 ms after the press or, on a
    /// machine that let it go later, right then.
    pub(crate) fn release_once_let_go(&self, pressed: Instant) {
        self.until("the audio let go while the key is down", |did| {
            did.let_go_at.is_some()
        });
        self.release(pressed, Duration::from_millis(1000));
    }

    /// Looks at the server while the key is down since `pressed` and the
    /// hold time isn't over: `handed` says whether the server was handed
    /// anything, which it never may be. Each look counts only where the
    /// clock still reads before the hold time after it.
    pub(crate) fn hands_nothing_before_the_hold_time(
        &self,
        pressed: Instant,
        mut handed: impl FnMut() -> bool,
    ) {
        loop {
            let something = handed() || self.did.lock().unwrap().let_go_at.is_some();
            if pressed.elapsed() >= HOLD_TIME {
                return;
            }
            assert!(!something, "handed to the server before the hold time");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until `done` holds of what the runner did, [`SOON`] at most.
    pub(crate) fn until(&self, what: &str, done: impl Fn(&Did) -> bool) {
        let limit = Instant::now() + SOON;
        while !done(&self.did.lock().unwrap()) {
            assert!(Instant::now() < limit, "waited in vain for: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A hold shortcut goes down, an instruction key cuts, and something ends or
/// drops the recording: each in ms after the press.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Way {
    pub name: &'static str,
    /// When the instruction key goes down.
    cut_at: u64,
    /// When the hold shortcut goes up.
    up_at: u64,
    /// Escape, where it comes.
    escape_at: Option<u64>,
    /// Whether the profile in front takes the instruction key; where not,
    /// the recording is the hold shortcut's alone still.
    cuts: bool,
    /// The hold shortcut let go of drops it: a tap, the instruction key up
    /// already.
    drops: bool,
}

/// The instruction key around the hold time of 300 ms.
pub(crate) const WAYS: [Way; 7] = [
    Way {
        drops: true,
        ..Way::cut("cut and let go of before the hold time", 100, 290)
    },
    Way {
        drops: true,
        ..Way::cut("cut right before the hold time", 280, 299)
    },
    Way::cut("cut before the hold time, let go of after it", 290, 420),
    Way::cut("cut right after the hold time", 310, 420),
    Way {
        escape_at: Some(110),
        ..Way::cut("cancelled right after the cut", 100, 600)
    },
    Way {
        escape_at: Some(250),
        ..Way::cut("cancelled before the hold time", 100, 600)
    },
    Way {
        cuts: false,
        drops: true,
        ..Way::cut("the profile in front cuts nothing", 100, 290)
    },
];

impl Way {
    const fn cut(name: &'static str, cut_at: u64, up_at: u64) -> Self {
        Self {
            name,
            cut_at,
            up_at,
            escape_at: None,
            cuts: true,
            drops: false,
        }
    }

    /// Plays it with `who` deciding, to the recording's end: with the end
    /// shortcut where nothing else ends or drops it. What was done, once the
    /// texts are written.
    pub(crate) fn play(&self, who: DecidedBy, manager: &TranscriptionManager) -> Did {
        let keys = Coordinated::over_the_user_s_keys(who, manager, self.cuts);
        let ms = Duration::from_millis;
        let pressed = keys.press();
        keys.instruction_key(pressed, ms(self.cut_at), true);
        if let Some(at) = self.escape_at {
            let at = pressed + ms(at);
            std::thread::sleep(at.saturating_duration_since(Instant::now()));
            keys.coordinator.cancel();
        } else {
            keys.instruction_key(pressed, ms(self.cut_at + 5), false);
        }
        keys.release(pressed, ms(self.up_at));
        if self.escape_at.is_none() && !self.drops {
            keys.end_key(pressed, ms(800));
        }
        let over = |did: &Did| did.stopped + did.discarded + did.cancelled == 1;
        keys.until(self.name, over);
        let did = std::mem::take(&mut *keys.did.lock().unwrap());
        did
    }

    /// Nothing that `did` recorded is missing in its texts, whose runs got
    /// `runs` samples each, nor went a recording dropped uncut anywhere. The
    /// preview, of which `at_the_server` frames came to one, got no more than
    /// until it ended for the cut, and an instruction dropped went nowhere.
    pub(crate) fn holds(&self, did: &Did, runs: &[usize], at_the_server: usize) {
        let said = format!("{}: runs {runs:?}, preview {at_the_server}", self.name);
        let samples = |frames: u32| frames as usize * FRAME;
        let Some(cut) = did.cut else {
            assert!(!self.cuts && did.discarded == 1, "dropped: {said}");
            assert!(did.let_go_at.is_none(), "nothing was let go: {said}");
            assert_eq!((runs, at_the_server), (&[][..], 0), "{said}");
            return;
        };
        assert!(self.cuts && cut > 0, "cut: {said}");
        let ended = did.preview_ended.expect("the text section's run is over");
        assert!(at_the_server <= ended as usize, "no instruction: {said}");
        if self.escape_at.is_some() || self.drops {
            let dropped = (did.discarded, did.cancelled);
            let by_a_key = u32::from(self.drops);
            assert_eq!(dropped, (by_a_key, 1 - by_a_key), "{said}");
            // The text went out at the cut, before anybody dropped it.
            assert!(runs.iter().all(|run| *run == samples(cut)), "{said}");
            assert!(runs.len() <= 1, "no instruction: {said}");
        } else {
            assert_eq!(did.stopped, 1, "{said}");
            let mut whole = vec![samples(cut), samples(did.frames - cut)];
            // A busy machine may end it with nothing after the cut.
            whole.retain(|run| *run > 0);
            assert_eq!(runs, whole, "the text and the instruction: {said}");
        }
    }

    /// A line of the table of what came where, in ms of audio.
    pub(crate) fn line(&self, did: &Did, runs: &[usize], at_the_server: usize) -> String {
        let ms = |samples: usize| samples / 16;
        let runs: Vec<usize> = runs.iter().map(|run| ms(*run)).collect();
        format!(
            "| {} | {} ms | {} ms | {runs:?} ms |",
            self.name,
            ms(did.frames as usize * FRAME),
            ms(at_the_server * FRAME),
        )
    }
}

pub(crate) const TABLE: &str =
    "| way | recorded | preview at the server | the texts' runs |\n|---|---|---|---|";
