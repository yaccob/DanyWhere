//! The real thread of `TranscriptionCoordinator`, its timers included, with an
//! executor that records what it has it do. Every test here runs twice, once
//! with each of the two runs deciding ([`WHO`], `coordinator_decides_tests.rs`
//! and `rules_decide_tests.rs`): what the thread does is the same.
//!
//! The executor hands over the settings the keys follow and the workflow they
//! make, as the app's does (`coordinator_effects::AppEffects`), and the keys
//! come as the app's shortcuts report them: with the binding they are
//! registered under and their combination, and each that is tapped goes up.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::super::workflow_taken_down::{end, settled, start, stored_on};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation, PostProcessMode};
use crate::workflow::complete::is_marked;
use crate::workflow::Kept;

/// The start and hold shortcut's combination.
const KEYS: &str = "ctrl+space";
/// The bindings it is registered under.
const START_BINDING: &str = "start_key:transcribe";
const HOLD_BINDING: &str = "hold_key:transcribe";
/// The end shortcuts there are, each on a key of its own unless a test puts
/// it on another.
const ENDS: [(&str, &str); 2] = [("send", "f8"), ("line", "f9")];
const INSTRUCTION: &str = "tab";
/// The system and the keyboard library that hold no key back.
const PLATFORM: KeyPlatform = KeyPlatform::Macos;
const LIBRARY: KeyboardImplementation = KeyboardImplementation::Tauri;

/// The settings the keys follow now, and their workflow: complete where the
/// rules decide, as the lists make it where the coordinator does.
struct Applies {
    settings: AppSettings,
    kept: Arc<Kept>,
}

impl Applies {
    /// Of `settings` with the lists `change` makes. The workflow is made here,
    /// on the test's thread, since [`WHO`] is chosen for that one alone.
    fn with(mut settings: AppSettings, change: impl FnOnce(&mut AppSettings)) -> Self {
        change(&mut settings);
        WHO.while_it_decides(|| {
            settings.workflow = None;
            let settings = settled(settings, PLATFORM);
            let kept = crate::workflow::make(
                &ProfileValues::from_settings(&settings),
                settings.hold_threshold_ms,
                PLATFORM,
                settings.keyboard_implementation,
            );
            assert!(kept.runs, "the workflow runs");
            let complete = is_marked(&kept.made.workflow);
            assert_eq!(complete, WHO == DecidedBy::Rules, "as {WHO:?} reads it");
            let kept = Arc::new(kept);
            Self { settings, kept }
        })
    }

    /// The combination of the end shortcut `id`.
    fn end_keys(&self, id: &str) -> String {
        let mut ends = self.settings.end_keys.iter();
        let end = ends.find(|end| end.id == id);
        end.expect("an end shortcut").shortcut.clone()
    }
}

fn locked<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The start or hold shortcut `binding_id` is registered for.
fn entry_of(binding_id: &str) -> String {
    let id = crate::start_keys::start_id_of(binding_id);
    let id = id.or_else(|| crate::start_keys::hold_id_of(binding_id));
    id.unwrap_or(binding_id).to_string()
}

/// What the coordinator thread had the executor do.
#[derive(Debug, PartialEq)]
enum Did {
    Start(String),
    Stop {
        binding: String,
        end: EndChoice,
    },
    Phase(RecordingPhase),
    LockedChanged(bool),
    Discard(String),
    BeginInstruction {
        binding: String,
        instruction: String,
    },
    Panicked,
    /// A start refused while an update's restart holds starts off.
    Held {
        binding: String,
    },
}

/// An executor that reports what it was asked to do.
struct FakeEffects {
    did: mpsc::Sender<Did>,
    /// The keys that apply now.
    applies: Arc<Mutex<Applies>>,
    /// Whether each start begins recording; `true` once these run out.
    start_results: VecDeque<bool>,
    /// Whether a recording is cut for its instruction.
    cuts: bool,
    /// How many of the next starts panic.
    panicking_starts: usize,
    /// How many of the next stops panic.
    panicking_stops: usize,
    /// What the app's recorder says: recording from a start that began
    /// until a stop, a discard or a cancel.
    recorder: Arc<std::sync::atomic::AtomicBool>,
    /// The clean-ups a cancel ran, one entry each.
    cleanups: Arc<Mutex<Vec<&'static str>>>,
    /// What each cancel found, in order.
    cancellings: Arc<Mutex<Vec<Cancelling>>>,
    /// While set, a start waits for a word on it before it returns, as a
    /// microphone that takes its time to open.
    start_gate: Option<mpsc::Receiver<()>>,
    /// Every phase the coordinator published, in order.
    phases: Arc<Mutex<Vec<DictationPhase>>>,
    /// The bindings whose recordings came to count as tapped, in order.
    taps: Arc<Mutex<Vec<String>>>,
    /// What the coordinator told of an instruction key that holds the
    /// recording, in order.
    instruction_holds: Arc<Mutex<Vec<String>>>,
    /// When the last recording that ended was ended.
    ended_at: Arc<Mutex<Option<Instant>>>,
}

impl EffectRunner for FakeEffects {
    fn keep_keys(&mut self, kept: crate::workflow::orders::KeptKeys) {
        *locked(&self.ended_at) = kept.until;
    }

    fn instruction_key_holds(&mut self, instruction_id: &str) {
        locked(&self.instruction_holds).push(format!("holds {instruction_id}"));
    }

    fn instruction_key_let_go(&mut self) {
        locked(&self.instruction_holds).push("let go".to_string());
    }

    fn tapped(&mut self, binding_id: &str) {
        locked(&self.taps).push(entry_of(binding_id));
    }

    fn start(&mut self, binding_id: &str, _hotkey: &str) -> bool {
        let _ = self.did.send(Did::Start(entry_of(binding_id)));
        if self.panicking_starts > 0 {
            self.panicking_starts -= 1;
            panic!("a start that panics (test)");
        }
        if let Some(gate) = &self.start_gate {
            let _ = gate.recv_timeout(ACTS_WITHIN);
        }
        let began = self.start_results.pop_front().unwrap_or(true);
        if began {
            self.recorder
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
        began
    }

    fn stop(&mut self, binding_id: &str, _hotkey: &str, end: &EndChoice) {
        self.recorder
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = self.did.send(Did::Stop {
            binding: entry_of(binding_id),
            end: end.clone(),
        });
        if self.panicking_stops > 0 {
            self.panicking_stops -= 1;
            panic!("a stop that panics (test)");
        }
    }

    fn start_held(&mut self, binding_id: &str) {
        let _ = self.did.send(Did::Held {
            binding: entry_of(binding_id),
        });
    }

    fn panicked(&mut self) {
        let _ = self.did.send(Did::Panicked);
    }

    fn phase(&mut self, phase: RecordingPhase) {
        let _ = self.did.send(Did::Phase(phase));
    }

    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        if let Some(locked) = PhaseChange::between(from, to).locked {
            let _ = self.did.send(Did::LockedChanged(locked));
        }
        locked(&self.phases).push(to);
    }

    fn cancel(&mut self, cancelling: &Cancelling) {
        self.recorder
            .store(false, std::sync::atomic::Ordering::SeqCst);
        locked(&self.cleanups).push("cancel");
        locked(&self.cancellings).push(*cancelling);
    }

    fn discard(&mut self, binding_id: &str) {
        self.recorder
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let _ = self.did.send(Did::Discard(entry_of(binding_id)));
    }

    fn begin_instruction(&mut self, binding_id: &str, instruction_id: &str, _: Instant) -> bool {
        let _ = self.did.send(Did::BeginInstruction {
            binding: entry_of(binding_id),
            instruction: instruction_id.to_string(),
        });
        self.cuts
    }

    fn roles(&mut self, binding_id: &str) -> Roles {
        let applies = locked(&self.applies);
        crate::workflow::roles::roles(&applies.kept, &applies.settings, binding_id)
    }

    fn workflow(&mut self) -> Option<Arc<Kept>> {
        Some(Arc::clone(&locked(&self.applies).kept))
    }

    fn workflow_layer(&mut self) -> Option<String> {
        Some(crate::profiles::DEFAULT_PROFILE_ID.to_string())
    }
}

/// Long enough for the thread to act, even on a busy machine.
const ACTS_WITHIN: Duration = Duration::from_secs(5);
/// How long nothing more may happen once the expected effects came.
const QUIET_FOR: Duration = Duration::from_millis(150);
/// Longer than `DEBOUNCE`, so the next press of a key counts.
const AFTER_DEBOUNCE: Duration = Duration::from_millis(40);

const TRANSCRIBE: &str = "transcribe";

/// The real coordinator thread with a [`FakeEffects`].
struct Running {
    coordinator: TranscriptionCoordinator,
    did: mpsc::Receiver<Did>,
    applies: Arc<Mutex<Applies>>,
    /// The fake recorder's state (`FakeEffects::recorder`).
    recorder: Arc<std::sync::atomic::AtomicBool>,
    /// The clean-ups cancels ran (`FakeEffects::cleanups`).
    cleanups: Arc<Mutex<Vec<&'static str>>>,
    /// What the cancels found (`FakeEffects::cancellings`).
    cancellings: Arc<Mutex<Vec<Cancelling>>>,
    /// Lets a start held open by [`running_gated`] return.
    open_microphone: Option<mpsc::Sender<()>>,
    /// The phases published (`FakeEffects::phases`).
    phases: Arc<Mutex<Vec<DictationPhase>>>,
    /// The recordings that came to count as tapped (`FakeEffects::taps`).
    taps: Arc<Mutex<Vec<String>>>,
    /// What was told of an instruction key that holds the recording
    /// (`FakeEffects::instruction_holds`).
    instruction_holds: Arc<Mutex<Vec<String>>>,
    ended_at: Arc<Mutex<Option<Instant>>>,
}

fn running(keys_ends: &[(&str, &str)], start_results: &[bool]) -> Running {
    running_cutting(keys_ends, start_results, true)
}

/// [`running`] whose recordings are cut for an instruction, or not
/// (`cuts`).
fn running_cutting(keys_ends: &[(&str, &str)], start_results: &[bool], cuts: bool) -> Running {
    running_with(keys_ends, start_results, cuts, 0, 0)
}

/// [`running`] whose next `panicking_starts` starts and
/// `panicking_stops` stops panic.
fn running_panicking(panicking_starts: usize, panicking_stops: usize) -> Running {
    running_with(&[], &[], true, panicking_starts, panicking_stops)
}

fn running_with(
    keys_ends: &[(&str, &str)],
    start_results: &[bool],
    cuts: bool,
    panicking_starts: usize,
    panicking_stops: usize,
) -> Running {
    running_built(
        keys_ends,
        start_results,
        cuts,
        panicking_starts,
        panicking_stops,
        false,
    )
}

/// [`running`] whose starts each wait for
/// [`Running::open_microphone`] before they return.
fn running_gated(keys_ends: &[(&str, &str)]) -> Running {
    running_built(keys_ends, &[], true, 0, 0, true)
}

fn running_built(
    keys_ends: &[(&str, &str)],
    start_results: &[bool],
    cuts: bool,
    panicking_starts: usize,
    panicking_stops: usize,
    gated: bool,
) -> Running {
    let (tx, did) = mpsc::channel();
    let recorder = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let cleanups = Arc::new(Mutex::new(Vec::new()));
    let cancellings = Arc::new(Mutex::new(Vec::new()));
    let phases = Arc::new(Mutex::new(Vec::new()));
    let taps = Arc::new(Mutex::new(Vec::new()));
    let instruction_holds = Arc::new(Mutex::new(Vec::new()));
    let ended_at = Arc::default();
    let (open_microphone, start_gate) = if gated {
        let (open, gate) = mpsc::channel();
        (Some(open), Some(gate))
    } else {
        (None, None)
    };
    let on_the_start = |id: &str| keys_ends.contains(&(TRANSCRIBE, id));
    let ends = ENDS.map(|(id, own)| end(id, if on_the_start(id) { KEYS } else { own }));
    let applies = Applies::with(stored_on(PLATFORM, LIBRARY), |settings| {
        settings.start_keys = vec![start(TRANSCRIBE, KEYS)];
        settings.hold_keys = Vec::new();
        settings.end_keys = ends.to_vec();
        settings.instruction_keys = vec![end(INSTRUCTION, INSTRUCTION)];
        settings.post_process_mode = PostProcessMode::WithInstructionKey;
    });
    let applies = Arc::new(Mutex::new(applies));
    let runner = FakeEffects {
        did: tx,
        applies: Arc::clone(&applies),
        start_results: start_results.iter().copied().collect(),
        cuts,
        panicking_starts,
        panicking_stops,
        recorder: Arc::clone(&recorder),
        cleanups: Arc::clone(&cleanups),
        cancellings: Arc::clone(&cancellings),
        start_gate,
        phases: Arc::clone(&phases),
        taps: Arc::clone(&taps),
        instruction_holds: Arc::clone(&instruction_holds),
        ended_at: Arc::clone(&ended_at),
    };
    let coordinator = WHO.while_it_decides(|| TranscriptionCoordinator::with_runner(runner));
    Running {
        coordinator,
        did,
        applies,
        recorder,
        cleanups,
        cancellings,
        open_microphone,
        phases,
        taps,
        instruction_holds,
        ended_at,
    }
}

impl Running {
    /// The next `n` things done, and whatever else follows within
    /// `QUIET_FOR`.
    fn next(&self, n: usize) -> Vec<Did> {
        let mut got = Vec::new();
        while got.len() < n {
            match self.did.recv_timeout(ACTS_WITHIN) {
                Ok(did) => got.push(did),
                Err(_) => return got,
            }
        }
        while let Ok(extra) = self.did.recv_timeout(QUIET_FOR) {
            got.push(extra);
        }
        got
    }

    /// The person changes the lists or the hold time; at rest, or it waits
    /// for that.
    fn settings(&self, change: impl FnOnce(&mut AppSettings)) {
        let mut applies = locked(&self.applies);
        let mut changed = applies.settings.clone();
        change(&mut changed);
        let made_of = |of: &AppSettings| {
            let values = ProfileValues::from_settings(of);
            (values, of.hold_threshold_ms, of.keyboard_implementation)
        };
        if made_of(&changed) != made_of(&applies.settings) {
            *applies = Applies::with(changed, |_| {});
        }
    }

    /// The hold time from now on.
    fn hold_time(&self, hold: Duration) {
        self.settings(|settings| settings.hold_threshold_ms = hold.as_millis() as u64);
    }

    /// [`KEYS`] is in the lists of `mode`, with `hold` as the hold time where
    /// one is given.
    fn lists(&self, mode: ShortcutActivation, hold: Option<Duration>) {
        let starts = mode != ShortcutActivation::PushToTalk;
        let holds = mode != ShortcutActivation::Toggle;
        self.settings(|settings| {
            let starts = starts.then(|| start(TRANSCRIBE, KEYS));
            let holds = holds.then(|| end(TRANSCRIBE, KEYS));
            settings.start_keys = starts.into_iter().collect();
            settings.hold_keys = holds.into_iter().collect();
            if let Some(hold) = hold {
                settings.hold_threshold_ms = hold.as_millis() as u64;
            }
        });
    }

    /// A key's edge, its combination in the lists of `mode`.
    fn key(&self, mode: ShortcutActivation, is_pressed: bool, threshold: Duration) {
        self.lists(mode, Some(threshold));
        self.edge(mode, is_pressed, threshold, Instant::now());
    }

    /// [`Running::key`], heard of only now although it was at `at`.
    fn key_at(&self, mode: ShortcutActivation, is_pressed: bool, threshold: Duration, at: Instant) {
        self.lists(mode, Some(threshold));
        self.edge(mode, is_pressed, threshold, at);
    }

    fn edge(&self, mode: ShortcutActivation, is_pressed: bool, threshold: Duration, at: Instant) {
        let binding_id = match mode {
            ShortcutActivation::PushToTalk => HOLD_BINDING,
            ShortcutActivation::Toggle | ShortcutActivation::HoldOrToggle => START_BINDING,
        };
        self.coordinator
            .send_input(binding_id, KEYS, is_pressed, threshold, at);
    }

    /// The start shortcut alone is tapped.
    fn toggle_press(&self) {
        self.lists(ShortcutActivation::Toggle, None);
        for is_pressed in [true, false] {
            let now = Instant::now();
            self.edge(ShortcutActivation::Toggle, is_pressed, Duration::ZERO, now);
        }
    }

    /// The end shortcut `id` is tapped.
    fn end_key(&self, id: &str) {
        for is_pressed in [true, false] {
            self.end_edge(id, is_pressed, Instant::now());
        }
    }

    /// An edge of the end shortcut `id` at `at`.
    fn end_edge(&self, id: &str, is_pressed: bool, at: Instant) {
        let keys = locked(&self.applies).end_keys(id);
        self.coordinator
            .send_end_key(id, &keys, is_pressed, Duration::ZERO, at);
    }

    /// The hold shortcut alone has the combination from now on, and the
    /// library holds its press back from the app in front.
    fn holds_back(&self) {
        self.lists(ShortcutActivation::PushToTalk, None);
        self.settings(|settings| {
            settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        });
    }

    /// The library's report on the press of [`Self::holds_back`].
    fn tap_through(&self, phase: TapThroughPhase) {
        self.tap_through_at(phase, Instant::now());
    }

    fn tap_through_at(&self, phase: TapThroughPhase, at: Instant) {
        self.coordinator
            .send_tap_through(HOLD_BINDING, KEYS, phase, at);
    }

    /// A cancel as the app hands it in (Escape, the overlay, the tray, the
    /// command): the coordinator cleans up (`FakeEffects::cancel`).
    fn cancel(&self) {
        self.coordinator.cancel();
    }

    /// The phases the coordinator published so far, in order.
    fn phases(&self) -> Vec<DictationPhase> {
        locked(&self.phases).clone()
    }

    /// What was told of an instruction key that holds the recording: waits
    /// for so `many`, and then whether more comes.
    fn instruction_holds(&self, many: usize) -> Vec<String> {
        let waited = Instant::now();
        while locked(&self.instruction_holds).len() < many && waited.elapsed() < ACTS_WITHIN {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(QUIET_FOR);
        locked(&self.instruction_holds).clone()
    }

    /// The clean-ups the cancels ran so far.
    fn cleanups(&self) -> Vec<&'static str> {
        locked(&self.cleanups).clone()
    }

    /// What the cancels found so far.
    fn cancellings(&self) -> Vec<Cancelling> {
        locked(&self.cancellings).clone()
    }

    /// The phase, once the coordinator's thread took what it was sent.
    fn settled_phase(&self) -> DictationPhase {
        std::thread::sleep(QUIET_FOR);
        self.coordinator.phase()
    }

    /// A start held open by [`running_gated`] returns.
    fn open_microphone(&self) {
        if let Some(open) = &self.open_microphone {
            let _ = open.send(());
        }
    }

    /// The dictation flow ended, however (its `Finished` guard).
    fn flow_finished(&self) {
        self.coordinator.notify_processing_finished();
    }
}

fn locked_start() -> Vec<Did> {
    vec![
        Did::Start(TRANSCRIBE.into()),
        Did::Phase(RecordingPhase::Started),
        Did::Phase(RecordingPhase::Locked),
        Did::LockedChanged(true),
    ]
}

fn stopped(end: EndChoice, was_locked: bool) -> Vec<Did> {
    let mut did = vec![
        Did::Stop {
            binding: TRANSCRIBE.into(),
            end,
        },
        Did::Phase(RecordingPhase::Stopped),
    ];
    if was_locked {
        did.push(Did::LockedChanged(false));
    }
    did
}

// DanyWhere: a panic while handling one command drops that take only
// (review finding 25): the thread goes on, and the next press records.

#[test]
fn a_start_that_panics_drops_its_take_and_the_next_press_records_again() {
    let run = running_panicking(1, 0);
    run.toggle_press();
    assert_eq!(
        run.next(4),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Discard(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Cancelled),
            Did::Panicked,
        ]
    );
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn a_stop_that_panics_ends_the_lock_and_the_next_press_records_again() {
    let run = running_panicking(0, 1);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.end_key("send");
    assert_eq!(
        run.next(4),
        vec![
            Did::Stop {
                binding: TRANSCRIBE.into(),
                end: EndChoice::Key("send".into()),
            },
            Did::Phase(RecordingPhase::Cancelled),
            Did::Panicked,
            Did::LockedChanged(false),
        ]
    );
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

// DanyWhere: the instruction key through the thread (variant b).

fn began_instruction() -> Did {
    Did::BeginInstruction {
        binding: TRANSCRIBE.into(),
        instruction: "tab".into(),
    }
}

#[test]
fn the_thread_goes_on_to_the_instruction_and_a_held_release_sends_it() {
    let run = running(&[], &[]);
    run.hold_time(Duration::ZERO);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_instruction_key("tab", "tab", true, Duration::ZERO, Instant::now());
    assert_eq!(run.next(1), vec![began_instruction()]);
    run.coordinator
        .send_instruction_key("tab", "tab", false, Duration::ZERO, Instant::now());
    assert_eq!(
        run.next(3),
        stopped(EndChoice::Instruction("tab".into()), true)
    );
}

#[test]
fn the_thread_sends_a_tapped_instruction_with_an_end_shortcut() {
    let run = running(&[], &[]);
    // A threshold no release reaches, however slow the machine.
    let threshold = Duration::from_secs(2);
    run.hold_time(threshold);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_instruction_key("tab", "tab", true, threshold, Instant::now());
    run.coordinator
        .send_instruction_key("tab", "tab", false, threshold, Instant::now());
    run.coordinator
        .send_instruction_key("tab", "tab", true, threshold, Instant::now());
    assert_eq!(run.next(1), vec![began_instruction()], "once only");
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
}

#[test]
fn the_thread_tells_that_a_tapped_instruction_key_no_longer_holds() {
    // A239, 4: an instruction key that cut holds the recording, so the
    // keys stay those of the profile it began in where the one in front
    // has none on it; tapped, it locked the instruction and holds nothing
    // any more, as a tapped start shortcut, so the keys follow the profile
    // in front again (`app_profiles::HeldKey::instruction_let_go`).
    // By the rules the keys are those of the profile in front whether a key
    // is held or not (`app_profiles::HeldKey::keys_layer`), so nobody is told
    // of either. What ends an instruction tapped here once the other profile
    // is in front holds `an_instruction_tapped_in_another_profile` of the app.
    let told = |words: &[&str]| -> Vec<String> {
        let told = words.iter().filter(|_| WHO != DecidedBy::Rules);
        told.map(|word| word.to_string()).collect()
    };
    let run = running(&[], &[]);
    let threshold = Duration::from_secs(2);
    run.hold_time(threshold);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_instruction_key("tab", "tab", true, threshold, Instant::now());
    assert_eq!(run.next(1), vec![began_instruction()]);
    let holds = told(&["holds tab"]);
    assert_eq!(run.instruction_holds(holds.len()), holds);
    run.coordinator
        .send_instruction_key("tab", "tab", false, threshold, Instant::now());
    let let_go = told(&["holds tab", "let go"]);
    assert_eq!(
        run.instruction_holds(let_go.len()),
        let_go,
        "tapped, it holds nothing"
    );
    // Its next press and release, during the locked instruction, tell
    // nothing more; an end shortcut sends.
    run.coordinator
        .send_instruction_key("tab", "tab", true, threshold, Instant::now());
    run.coordinator
        .send_instruction_key("tab", "tab", false, threshold, Instant::now());
    assert_eq!(run.instruction_holds(let_go.len()), let_go);
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
}

#[test]
fn the_thread_leaves_the_end_to_an_instruction_key_that_is_down() {
    // ⌃⇧Space held, ⇥ down, ⌃⇧Space up: nothing (review finding 3);
    // ⇥ up, held: sent with ⇥'s values.
    let run = running(&[], &[]);
    run.key(ShortcutActivation::PushToTalk, true, Duration::ZERO);
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Started)
        ]
    );
    run.coordinator
        .send_instruction_key("tab", "tab", true, Duration::ZERO, Instant::now());
    assert_eq!(run.next(1), vec![began_instruction()]);
    run.key(ShortcutActivation::PushToTalk, false, Duration::ZERO);
    // The grace window passes: the recording outlives its key now.
    assert_eq!(
        run.next(2),
        vec![Did::Phase(RecordingPhase::Locked), Did::LockedChanged(true)]
    );
    run.coordinator
        .send_instruction_key("tab", "tab", false, Duration::ZERO, Instant::now());
    assert_eq!(
        run.next(3),
        stopped(EndChoice::Instruction("tab".into()), true)
    );
}

#[test]
fn the_thread_records_the_text_on_when_the_recording_was_not_cut() {
    let run = running_cutting(&[], &[], false);
    run.hold_time(Duration::ZERO);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_instruction_key("tab", "tab", true, Duration::ZERO, Instant::now());
    assert_eq!(run.next(1), vec![began_instruction()]);
    // Its release sends nothing: the recording records its text.
    run.coordinator
        .send_instruction_key("tab", "tab", false, Duration::ZERO, Instant::now());
    assert_eq!(run.next(0), vec![]);
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
}

/// The same with a hold time that passes before the key goes up.
#[test]
fn the_thread_records_the_text_on_when_a_held_key_did_not_cut_it() {
    let run = running_cutting(&[], &[], false);
    let threshold = Duration::from_millis(100);
    run.hold_time(threshold);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_instruction_key("tab", "tab", true, threshold, Instant::now());
    assert_eq!(run.next(1), vec![began_instruction()]);
    std::thread::sleep(threshold);
    run.coordinator
        .send_instruction_key("tab", "tab", false, threshold, Instant::now());
    assert_eq!(run.next(0), vec![]);
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
}

#[test]
fn the_thread_ignores_an_instruction_key_without_a_recording() {
    let run = running(&[], &[]);
    run.coordinator
        .send_instruction_key("tab", "tab", true, Duration::ZERO, Instant::now());
    run.coordinator
        .send_instruction_key("tab", "tab", false, Duration::ZERO, Instant::now());
    assert!(run.next(0).is_empty());
}

#[test]
fn the_thread_starts_a_locked_recording_on_a_toggle_press() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn the_thread_ends_on_the_second_press_with_the_end_of_its_combination() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
}

#[test]
fn the_thread_ignores_a_second_press_without_an_end_and_an_end_shortcut_ends() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(0), vec![], "the recording goes on");
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
}

#[test]
fn the_thread_ends_push_to_talk_with_its_hold_end_on_release() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    run.key(ShortcutActivation::PushToTalk, true, Duration::ZERO);
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Started)
        ]
    );
    run.key(ShortcutActivation::PushToTalk, false, Duration::ZERO);
    assert_eq!(
        run.next(2),
        stopped(EndChoice::Held(TRANSCRIBE.into()), false)
    );
}

#[test]
fn the_thread_ends_a_held_hold_or_toggle_key_on_release() {
    let run = running(&[], &[]);
    let threshold = Duration::from_millis(100);
    run.key(ShortcutActivation::HoldOrToggle, true, threshold);
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Started)
        ]
    );
    std::thread::sleep(Duration::from_millis(150));
    run.key(ShortcutActivation::HoldOrToggle, false, threshold);
    assert_eq!(
        run.next(2),
        stopped(EndChoice::Held(TRANSCRIBE.into()), false)
    );
}

#[test]
fn the_thread_locks_a_tapped_hold_or_toggle_recording() {
    let run = running(&[], &[]);
    // A threshold no tap reaches, however slow the machine.
    let threshold = Duration::from_secs(2);
    run.key(ShortcutActivation::HoldOrToggle, true, threshold);
    run.key(ShortcutActivation::HoldOrToggle, false, threshold);
    assert_eq!(run.next(4), locked_start(), "locked once the grace passed");
    run.end_key("line");
    assert_eq!(run.next(3), stopped(EndChoice::Key("line".into()), true));
}

#[test]
fn the_thread_reports_a_cancel_and_starts_afresh() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.cancel();
    assert_eq!(
        run.next(2),
        vec![
            Did::Phase(RecordingPhase::Cancelled),
            Did::LockedChanged(false)
        ]
    );
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn the_thread_starts_a_press_made_while_processing_once_it_finished() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(0), vec![], "remembered while processing");
    run.coordinator.notify_processing_finished();
    assert_eq!(run.next(4), locked_start());
}

/// Review finding 14, now that a cancel runs on the coordinator's thread:
/// a press remembered while the dictation was worked on starts its
/// recording when the flow ends, and a cancel after that drops that
/// recording, once, as any cancel while recording does.
#[test]
fn a_cancel_after_a_remembered_press_started_drops_that_recording_once() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.end_key("send");
    assert_eq!(run.next(3), stopped(EndChoice::Key("send".into()), true));
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(0), vec![], "remembered while processing");
    run.coordinator.notify_processing_finished();
    assert_eq!(run.next(4), locked_start());
    run.cancel();
    assert_eq!(
        run.next(2),
        vec![
            Did::Phase(RecordingPhase::Cancelled),
            Did::LockedChanged(false),
        ]
    );
    assert_eq!(run.cleanups(), vec!["cancel"]);
    // Idle again: the next press starts a recording.
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

/// A cancel cleans up itself: nothing is dropped twice.
#[test]
fn a_cancel_drops_nothing_more() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.cancel();
    let did = run.next(2);
    assert!(
        !did.iter().any(|did| matches!(did, Did::Discard(_))),
        "{did:?}"
    );
}

#[test]
fn a_start_that_fails_tells_the_windows_the_press_arrived() {
    // No microphone, one that won't open, a model that doesn't load: the
    // keys were heard, and the first setup's key test mustn't blame them.
    let run = running(&[(TRANSCRIBE, "send")], &[false]);
    run.toggle_press();
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::StartFailed)
        ]
    );
}

#[test]
fn the_thread_stays_idle_when_a_start_does_not_begin_recording() {
    let run = running(&[(TRANSCRIBE, "send")], &[false]);
    run.toggle_press();
    assert_eq!(
        run.next(2),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::StartFailed)
        ]
    );
    std::thread::sleep(AFTER_DEBOUNCE);
    // Idle again: the next press starts, it doesn't end anything.
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn the_thread_always_ends_on_a_second_remote_control_toggle() {
    let run = running(&[], &[]);
    run.coordinator
        .send_external_input(START_BINDING, "cli", EndChoice::Start(TRANSCRIBE.into()));
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_external_input(START_BINDING, "cli", EndChoice::Start(TRANSCRIBE.into()));
    assert_eq!(
        run.next(3),
        stopped(EndChoice::Start(TRANSCRIBE.into()), true)
    );
}

#[test]
fn the_thread_runs_a_service_started_recording_to_its_end() {
    let run = running(&[], &[]);
    run.coordinator.start_locked_recording(START_BINDING);
    assert_eq!(run.next(4), locked_start());
    run.coordinator.finish_recording_as(Some(EndChoice::Start(
        "transcribe_with_post_process".into(),
    )));
    assert_eq!(
        run.next(3),
        stopped(
            EndChoice::Start("transcribe_with_post_process".into()).by_no_key(),
            true
        )
    );
}

#[test]
fn the_thread_discards_a_short_press_of_a_hold_shortcut_alone() {
    let run = running(&[], &[]);
    // A threshold no press reaches, however slow the machine.
    let threshold = Duration::from_secs(2);
    run.key(ShortcutActivation::PushToTalk, true, threshold);
    run.key(ShortcutActivation::PushToTalk, false, threshold);
    assert_eq!(
        run.next(4),
        vec![
            Did::Start(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Started),
            Did::Discard(TRANSCRIBE.into()),
            Did::Phase(RecordingPhase::Cancelled),
        ]
    );
    // Idle again: the next press starts afresh.
    std::thread::sleep(AFTER_DEBOUNCE);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
}

#[test]
fn the_overlays_button_ends_a_recording_inserting_only() {
    let run = running(&[], &[]);
    run.toggle_press();
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .finish_recording_as(Some(EndChoice::InsertOnly));
    assert_eq!(run.next(3), stopped(EndChoice::InsertOnly, true));
}

#[test]
fn the_button_does_nothing_without_a_recording() {
    let run = running(&[], &[]);
    run.coordinator
        .finish_recording_as(Some(EndChoice::InsertOnly));
    assert_eq!(run.next(1), []);
}

// ---------------------------------------------------------------------
// The release that arrives late (2026-12-15): while another app holds the
// keys, the shortcuts come through macOS's system shortcuts, whose events
// wait for the main thread, and the start of a recording keeps that busy.
// ---------------------------------------------------------------------

#[test]
fn a_release_heard_of_late_counts_from_when_the_key_came_up() {
    let run = running(&[], &[]);
    let threshold = ms(300);
    let down = Instant::now();
    run.key_at(ShortcutActivation::HoldOrToggle, true, threshold, down);
    std::thread::sleep(ms(400));
    run.key_at(
        ShortcutActivation::HoldOrToggle,
        false,
        threshold,
        down + ms(80),
    );
    assert_eq!(run.next(4), locked_start(), "a tap of 80 ms records on");
}

#[test]
fn an_instruction_keys_release_heard_of_late_is_a_tap_too() {
    let run = running(&[], &[]);
    let threshold = ms(300);
    run.hold_time(threshold);
    run.toggle_press();
    run.next(4);
    let down = Instant::now();
    run.coordinator
        .send_instruction_key("tab", "tab", true, threshold, down);
    std::thread::sleep(ms(400));
    run.coordinator
        .send_instruction_key("tab", "tab", false, threshold, down + ms(80));
    let did = run.next(1);
    assert!(
        !did.iter().any(|did| matches!(did, Did::Stop { .. })),
        "the instruction is spoken on: {did:?}"
    );
}

// ---- a recording that comes to count as tapped ----------------------------

impl Running {
    fn taps(&self) -> Vec<String> {
        locked(&self.taps).clone()
    }
}

/// A press of a start and hold combination released before the threshold
/// is a tap: the executor hears of it once, so the overlay can show what
/// the end on that combination does (a new installation's post-processes).
#[test]
fn a_tapped_start_and_hold_combination_is_told_once() {
    let run = running(&[], &[]);
    // Long, so that a busy machine never makes the tap a hold.
    let threshold = Duration::from_secs(30);
    run.key(ShortcutActivation::HoldOrToggle, true, threshold);
    run.next(2);
    assert!(run.taps().is_empty(), "a press alone is no tap yet");
    run.key(ShortcutActivation::HoldOrToggle, false, threshold);
    run.next(2);
    assert_eq!(run.taps(), vec![TRANSCRIBE.to_string()]);
}

#[test]
fn a_held_start_and_hold_combination_is_no_tap() {
    let run = running(&[], &[]);
    let threshold = Duration::from_millis(1);
    run.key(ShortcutActivation::HoldOrToggle, true, threshold);
    run.next(2);
    std::thread::sleep(Duration::from_millis(20));
    run.key(ShortcutActivation::HoldOrToggle, false, threshold);
    run.next(3);
    assert!(run.taps().is_empty());
}

#[test]
fn a_start_shortcut_alone_counts_as_tapped_from_its_press() {
    let run = running(&[], &[]);
    run.key(ShortcutActivation::Toggle, true, Duration::ZERO);
    assert_eq!(run.next(4), locked_start());
    assert_eq!(run.taps(), vec![TRANSCRIBE.to_string()]);
}

/// Remote control and the services end with an end of their own, never the
/// one on the start combination: what shows stays as their start planned.
#[test]
fn remote_control_and_the_services_are_no_tap_of_a_key() {
    let run = running(&[], &[]);
    run.coordinator
        .send_external_input(START_BINDING, "cli", EndChoice::Start(TRANSCRIBE.into()));
    assert_eq!(run.next(4), locked_start());
    run.coordinator
        .send_external_input(START_BINDING, "cli", EndChoice::Start(TRANSCRIBE.into()));
    run.next(3);
    run.flow_finished();
    run.coordinator.start_locked_recording(START_BINDING);
    run.next(4);
    assert!(run.taps().is_empty());
}

/// What is typed right before a key goes up belongs to the recording it ends,
/// what is typed right after doesn't: the moment is the keyboard library's, not
/// the one it is heard of.
#[test]
fn a_held_key_ends_the_recording_when_the_library_says_it_went_up() {
    let run = running(&[], &[]);
    run.holds_back();
    let pressed = Instant::now() + Duration::from_secs(5);
    let up = pressed + Duration::from_secs(2);
    run.tap_through_at(TapThroughPhase::Pressed, pressed);
    run.tap_through_at(TapThroughPhase::Held, pressed + Duration::from_millis(400));
    run.tap_through_at(TapThroughPhase::Released, up);
    let did = run.next(3);
    assert!(
        matches!(did.last(), Some(Did::Phase(RecordingPhase::Stopped))),
        "{did:?}"
    );
    if WHO == DecidedBy::Rules {
        let until = locked(&run.ended_at).expect("it ended");
        assert!(up <= until && until < up + Duration::from_millis(1));
    }
}

#[path = "one_state_tests.rs"]
mod one_state;
#[path = "own_keys_tests.rs"]
mod own_keys;
#[path = "pinned_tests.rs"]
mod pinned;
#[path = "update_hold_tests.rs"]
mod update_hold;
