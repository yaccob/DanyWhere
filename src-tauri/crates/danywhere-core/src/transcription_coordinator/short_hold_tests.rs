//! A hold shortcut alone, released before its threshold: the runner hears
//! of it (`EffectRunner::held_too_short`), so the overlay can say why
//! nothing came of the press; nothing else that ends a recording early
//! counts as such a press.

use super::*;
use std::sync::{Arc, Mutex};

const HOLD: &str = "hold_key:hold_space";

/// A threshold no press in a test reaches, however slow the machine.
const NEVER_REACHED: Duration = Duration::from_secs(30);

/// What the runner was asked to do, in order.
#[derive(Default)]
struct Recorder {
    did: Vec<String>,
    /// The pressed combination is a start shortcut's too ("Auto").
    also_start: bool,
    /// Whether each start held back what would go to a server.
    held_back: Vec<bool>,
    /// How often the held-back audio was let go.
    let_go: u32,
    /// Whether the dictation's profile has the overlay on; a discard
    /// forgets that, as the app's does (`SessionLook::end`).
    overlay_on: bool,
    /// What each telling was given as "the overlay shows".
    told_with: Vec<bool>,
}

impl EffectRunner for Recorder {
    fn start(&mut self, binding_id: &str, _hotkey: &str) -> bool {
        self.did.push(format!("start {binding_id}"));
        true
    }
    fn stop(&mut self, binding_id: &str, _hotkey: &str, _end: &EndChoice) {
        self.did.push(format!("stop {binding_id}"));
    }
    fn discard(&mut self, binding_id: &str) {
        self.did.push(format!("discard {binding_id}"));
        self.overlay_on = true;
    }
    fn overlay_shows(&mut self) -> bool {
        self.overlay_on
    }
    fn held_too_short(&mut self, binding_id: &str, overlay_shows: bool) {
        self.did.push(format!("too short {binding_id}"));
        self.told_with.push(overlay_shows);
    }
    fn hold_back_server_audio(&mut self, held_back: bool) {
        self.held_back.push(held_back);
    }
    fn server_audio_may_go(&mut self) {
        self.let_go += 1;
    }
    fn phase(&mut self, _phase: RecordingPhase) {}
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, _cancelling: &Cancelling) {
        self.did.push("cancel".to_string());
    }
    fn roles(&mut self, binding_id: &str) -> crate::start_keys::Roles {
        crate::start_keys::Roles {
            start: self.also_start.then(|| binding_id.to_string()),
            hold: Some(binding_id.to_string()),
            ..Default::default()
        }
    }
    fn start_secret(&mut self, binding_id: &str, _hotkey: &str) -> bool {
        self.did.push(format!("secret {binding_id}"));
        true
    }
    fn reveal(&mut self, binding_id: &str) -> bool {
        self.did.push(format!("reveal {binding_id}"));
        true
    }
    fn discard_secret(&mut self, binding_id: &str) {
        self.did.push(format!("drop {binding_id}"));
    }
}

fn edge(is_pressed: bool, threshold: Duration) -> InputEvent {
    InputEvent {
        binding_id: HOLD.to_string(),
        hotkey_string: "ctrl+shift+space".to_string(),
        is_pressed,
        hold_threshold: threshold,
        external: None,
        received_at: Instant::now(),
        roles: crate::start_keys::Roles::default(),
    }
}

/// The thread with `runner`, its state and what it reported.
struct Thread {
    runner: Recorder,
    state: CoordinatorState,
    reported: Reported,
}

impl Thread {
    fn new(also_start: bool) -> Self {
        Self {
            runner: Recorder {
                also_start,
                overlay_on: true,
                ..Default::default()
            },
            state: CoordinatorState::new(),
            reported: Reported::default(),
        }
    }

    fn step(&mut self, step: Step) {
        handle_step(&mut self.runner, &mut self.state, &mut self.reported, step);
    }

    /// The key goes down and up again, and its grace window passes.
    fn press_and_release(&mut self, threshold: Duration) {
        self.step(Step::Command(Command::Input(edge(true, threshold))));
        self.step(Step::Command(Command::Input(edge(false, threshold))));
        self.step(Step::GraceExpired);
    }

    fn told(&self) -> bool {
        self.runner
            .did
            .iter()
            .any(|did| did.starts_with("too short"))
    }
}

#[test]
fn a_hold_shortcut_alone_released_too_soon_is_told_after_its_discard() {
    let mut thread = Thread::new(false);
    thread.press_and_release(NEVER_REACHED);
    assert_eq!(
        thread.runner.did,
        vec![
            format!("start {HOLD}"),
            format!("discard {HOLD}"),
            format!("too short {HOLD}"),
        ]
    );
}

#[test]
fn a_hold_long_enough_is_not_too_short() {
    let mut thread = Thread::new(false);
    thread.press_and_release(Duration::ZERO);
    assert_eq!(
        thread.runner.did,
        vec![format!("start {HOLD}"), format!("stop {HOLD}")]
    );
}

#[test]
fn a_shortcut_that_also_starts_by_tapping_is_never_too_short() {
    // A short press of it records on, hands-free: nothing is lost.
    let mut thread = Thread::new(true);
    thread.press_and_release(NEVER_REACHED);
    assert_eq!(thread.runner.did, vec![format!("start {HOLD}")]);
    assert!(!thread.told());
}

#[test]
fn a_hold_ended_by_a_cancel_is_not_too_short() {
    let mut thread = Thread::new(false);
    thread.step(Step::Command(Command::Input(edge(true, NEVER_REACHED))));
    thread.step(Step::Command(Command::Cancel));
    thread.step(Step::Command(Command::Input(edge(false, NEVER_REACHED))));
    thread.step(Step::GraceExpired);
    assert!(!thread.told(), "{:?}", thread.runner.did);
    assert!(thread.runner.did.contains(&"cancel".to_string()));
}

#[test]
fn a_tap_through_key_tapped_goes_to_the_app_without_a_word() {
    // macOS with handy-keys, a hold key without ⌃, ⌥ or ⌘: its short press
    // reaches the app in front on purpose.
    let mut thread = Thread::new(false);
    for phase in [TapThroughPhase::Pressed, TapThroughPhase::Tapped] {
        let mut input = edge(phase == TapThroughPhase::Pressed, Duration::ZERO);
        input.hotkey_string = "space".to_string();
        thread.step(Step::Command(Command::TapThrough { input, phase }));
    }
    assert_eq!(
        thread.runner.did,
        vec![format!("secret {HOLD}"), format!("drop {HOLD}")]
    );
}

// DanyWhere: what a hold shortcut alone's recording holds back from a
// server until its press is a dictation (A245).

#[test]
fn a_hold_shortcut_alone_holds_back_and_lets_nothing_go_when_released_too_soon() {
    let mut thread = Thread::new(false);
    thread.step(Step::Command(Command::Input(edge(true, NEVER_REACHED))));
    assert_eq!(thread.runner.held_back, vec![true], "told before its start");
    // Asked at any moment before the hold time, nothing goes.
    thread.step(Step::HoldTimeReached);
    thread.step(Step::Command(Command::Input(edge(false, NEVER_REACHED))));
    thread.step(Step::GraceExpired);
    assert_eq!(thread.runner.let_go, 0);
    assert!(thread.runner.did.contains(&format!("discard {HOLD}")));
    assert_eq!(thread.state.held_back, None, "gone with the recording");
}

#[test]
fn a_hold_shortcut_alone_lets_its_audio_go_at_the_hold_time_once() {
    let mut thread = Thread::new(false);
    let threshold = Duration::from_millis(300);
    thread.step(Step::Command(Command::Input(edge(true, threshold))));
    let (at, due) = thread.state.next_deadline().expect("a deadline");
    assert!(matches!(due, Step::HoldTimeReached));
    std::thread::sleep(at.saturating_duration_since(Instant::now()));
    thread.step(Step::HoldTimeReached);
    assert_eq!(thread.runner.let_go, 1);
    assert!(
        thread.state.next_deadline().is_none(),
        "nothing more to wait for"
    );
    thread.step(Step::HoldTimeReached);
    thread.step(Step::Command(Command::Input(edge(false, threshold))));
    thread.step(Step::GraceExpired);
    assert_eq!(thread.runner.let_go, 1);
    assert!(thread.runner.did.contains(&format!("stop {HOLD}")));
}

#[test]
fn a_release_waiting_out_its_grace_lets_nothing_go_though_the_hold_time_passes() {
    let mut thread = Thread::new(false);
    // The hold time lies inside the release's grace.
    let threshold = Duration::from_millis(20);
    let pressed = Instant::now();
    let mut down = edge(true, threshold);
    down.received_at = pressed;
    thread.step(Step::Command(Command::Input(down)));
    let mut up = edge(false, threshold);
    up.received_at = pressed + Duration::from_millis(10);
    thread.step(Step::Command(Command::Input(up)));
    let (_, due) = thread.state.next_deadline().expect("the grace");
    assert!(
        matches!(due, Step::GraceExpired),
        "only the grace is waited for"
    );
    std::thread::sleep(Duration::from_millis(30));
    thread.step(Step::HoldTimeReached);
    assert_eq!(thread.runner.let_go, 0);
    thread.step(Step::GraceExpired);
    assert_eq!(thread.runner.let_go, 0);
    assert!(thread.runner.did.contains(&format!("discard {HOLD}")));
}

#[test]
fn an_x11_repeat_that_takes_the_release_back_lets_the_audio_go_once_the_hold_time_and_its_grace_passed(
) {
    let mut thread = Thread::new(false);
    // Each edge carries the moment it happened, so a slow machine's late
    // steps don't move them.
    let threshold = Duration::from_millis(300);
    let pressed = Instant::now();
    let at = |ms: u64, is_pressed: bool| {
        let mut input = edge(is_pressed, threshold);
        input.received_at = pressed + Duration::from_millis(ms);
        Step::Command(Command::Input(input))
    };
    thread.step(at(0, true));
    thread.step(at(10, false));
    // The repeat's press cancels the release: the key is still down, and
    // the audio goes once the hold time and its grace passed.
    thread.step(at(40, true));
    assert_eq!(thread.runner.let_go, 0, "not before the hold time");
    let (due_at, due) = thread.state.next_deadline().expect("a deadline");
    assert!(matches!(due, Step::HoldTimeReached));
    assert!(due_at == pressed + threshold + Duration::from_millis(50));
    std::thread::sleep(due_at.saturating_duration_since(Instant::now()));
    thread.step(Step::HoldTimeReached);
    assert_eq!(thread.runner.let_go, 1);
}

#[test]
fn a_shortcut_that_also_starts_by_tapping_holds_nothing_back() {
    let mut thread = Thread::new(true);
    thread.press_and_release(NEVER_REACHED);
    assert_eq!(thread.runner.held_back, vec![false]);
    assert_eq!(thread.state.held_back, None);
}

#[test]
fn a_cancel_before_the_hold_time_lets_nothing_go() {
    let mut thread = Thread::new(false);
    thread.step(Step::Command(Command::Input(edge(true, NEVER_REACHED))));
    thread.step(Step::Command(Command::Cancel));
    thread.step(Step::HoldTimeReached);
    assert_eq!(thread.runner.let_go, 0);
    assert_eq!(thread.state.held_back, None);
}

#[test]
fn a_tap_through_key_reported_as_held_holds_nothing_back() {
    let mut thread = Thread::new(false);
    for phase in [TapThroughPhase::Pressed, TapThroughPhase::Held] {
        let mut input = edge(phase == TapThroughPhase::Pressed, Duration::ZERO);
        input.hotkey_string = "space".to_string();
        thread.step(Step::Command(Command::TapThrough { input, phase }));
    }
    assert_eq!(
        thread.runner.held_back,
        vec![false],
        "told before the reveal"
    );
    assert!(thread.runner.did.contains(&format!("reveal {HOLD}")));
}

/// A key's release reaches the coordinator after it happened: through the
/// keyboard's thread, on macOS without Accessibility through the main
/// thread and the look at the main key every 50 ms (`main_key`). A
/// release that happened before the hold time and arrives just after it
/// lets nothing go: the audio waits the release's grace past the hold
/// time.
#[test]
fn a_release_that_happened_before_the_hold_time_and_arrives_after_it_lets_nothing_go() {
    let mut thread = Thread::new(false);
    let threshold = Duration::from_millis(300);
    let pressed = Instant::now();
    let mut down = edge(true, threshold);
    down.received_at = pressed;
    thread.step(Step::Command(Command::Input(down)));
    let (at, due) = thread.state.next_deadline().expect("a deadline");
    assert!(matches!(due, Step::HoldTimeReached));
    assert!(
        at == pressed + threshold + Duration::from_millis(50),
        "the release's grace past the hold time"
    );
    // The coordinator's thread looks 10 ms after the hold time, and the
    // release is still on its way: nothing may go yet.
    assert!(
        !thread
            .state
            .lets_go(pressed + threshold + Duration::from_millis(10)),
        "nothing goes while a release may be on its way"
    );
    // The release that happened 5 ms before the hold time arrives.
    let mut up = edge(false, threshold);
    up.received_at = pressed + threshold - Duration::from_millis(5);
    thread.step(Step::Command(Command::Input(up)));
    thread.step(Step::GraceExpired);
    assert_eq!(thread.runner.let_go, 0);
    assert!(thread.runner.did.contains(&format!("discard {HOLD}")));
}

/// Held on past the hold time and its grace, the press lets its audio go.
#[test]
fn a_press_still_held_once_the_grace_past_its_hold_time_passed_lets_its_audio_go() {
    let mut thread = Thread::new(false);
    let threshold = Duration::from_millis(40);
    let pressed = Instant::now();
    let mut down = edge(true, threshold);
    down.received_at = pressed;
    thread.step(Step::Command(Command::Input(down)));
    let (at, _) = thread.state.next_deadline().expect("a deadline");
    std::thread::sleep(at.saturating_duration_since(Instant::now()));
    thread.step(Step::HoldTimeReached);
    assert_eq!(thread.runner.let_go, 1);
}

/// The overlay's setting is the dictation's profile's, asked before the
/// discard forgets it: a profile with the overlay off says nothing, and
/// one with it on says so although the settings in use have it off.
#[test]
fn the_overlay_is_asked_before_the_discard_lets_the_profile_s_look_go() {
    for profile_has_it_on in [false, true] {
        let mut thread = Thread::new(false);
        thread.runner.overlay_on = profile_has_it_on;
        thread.press_and_release(NEVER_REACHED);
        assert_eq!(thread.runner.told_with, vec![profile_has_it_on]);
    }
}

/// What [`SlowStart`] was asked to do.
#[derive(Default)]
struct SlowStartDid {
    let_go: u32,
    discarded: u32,
}

/// A runner whose start takes long, as the app's may that opens a
/// microphone for the first time, on the coordinator's thread: until the
/// key's release waits for that thread (`released`) and `until` is past.
struct SlowStart {
    released: std::sync::mpsc::Receiver<()>,
    until: Instant,
    did: Arc<Mutex<SlowStartDid>>,
    /// The workflow of the hold shortcut, which the app always hands over.
    kept: Arc<crate::workflow::Kept>,
}

impl EffectRunner for SlowStart {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        self.released.recv().expect("the release was sent");
        std::thread::sleep(self.until.saturating_duration_since(Instant::now()));
        true
    }
    fn stop(&mut self, _binding_id: &str, _hotkey: &str, _end: &EndChoice) {}
    fn discard(&mut self, _binding_id: &str) {
        self.did.lock().unwrap().discarded += 1;
    }
    fn server_audio_may_go(&mut self) {
        self.did.lock().unwrap().let_go += 1;
    }
    fn phase(&mut self, _phase: RecordingPhase) {}
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, _cancelling: &Cancelling) {}
    fn roles(&mut self, binding_id: &str) -> crate::start_keys::Roles {
        crate::start_keys::Roles {
            hold: Some(binding_id.to_string()),
            ..Default::default()
        }
    }
    fn workflow(&mut self) -> Option<Arc<crate::workflow::Kept>> {
        Some(Arc::clone(&self.kept))
    }
}

/// The workflow of [`HOLD`] alone, held after `threshold`.
fn hold_alone(threshold: Duration) -> crate::workflow::Kept {
    use crate::settings::KeyboardImplementation::Tauri;
    let mut settings = crate::settings::get_default_settings();
    settings.start_keys = Vec::new();
    settings.hold_keys = vec![super::workflow_taken_down::end("hold_space", SLOW_KEYS)];
    settings.end_keys = Vec::new();
    settings.instruction_keys = Vec::new();
    let values = crate::profiles::ProfileValues::from_settings(&settings);
    let hold_ms = threshold.as_millis() as u64;
    let macos = crate::append_text::KeyPlatform::Macos;
    crate::workflow::make(&values, hold_ms, macos, Tauri)
}

const SLOW_KEYS: &str = "ctrl+shift+space";

/// A start that takes longer than the hold time and its grace: the
/// release, which happened before the hold time and is waiting for the
/// coordinator's thread once the start is done, discards the press, and
/// nothing of it goes to a server meanwhile.
#[test]
fn a_release_waiting_behind_a_slow_start_lets_nothing_go() {
    for who in [DecidedBy::Coordinator, DecidedBy::Rules] {
        who.while_it_decides(|| a_release_waits_behind_a_slow_start(who));
    }
}

fn a_release_waits_behind_a_slow_start(who: DecidedBy) {
    let threshold = Duration::from_millis(300);
    let kept = hold_alone(threshold);
    assert!(kept.runs);
    let did = Arc::new(Mutex::new(SlowStartDid::default()));
    let (release_sent, released) = std::sync::mpsc::channel();
    let pressed = Instant::now();
    let coordinator = TranscriptionCoordinator::with_runner(SlowStart {
        released,
        until: pressed + threshold + RELEASE_GRACE + Duration::from_millis(50),
        did: Arc::clone(&did),
        kept: Arc::new(kept),
    });
    coordinator.send_input(HOLD, SLOW_KEYS, true, threshold, pressed);
    // The key went up 290 ms after its press, and its release reaches the
    // coordinator while the start still runs.
    coordinator.send_input(
        HOLD,
        SLOW_KEYS,
        false,
        threshold,
        pressed + Duration::from_millis(290),
    );
    release_sent.send(()).unwrap();
    let limit = Instant::now() + Duration::from_secs(10);
    while did.lock().unwrap().discarded == 0 {
        assert!(
            Instant::now() < limit,
            "{who:?}: the press was never discarded"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        did.lock().unwrap().let_go,
        0,
        "{who:?}: nothing goes to a server"
    );
}
