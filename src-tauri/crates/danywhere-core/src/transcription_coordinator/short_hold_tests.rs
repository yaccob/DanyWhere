//! A hold shortcut alone, released before its threshold: the runner hears
//! of it (`EffectRunner::held_too_short`), so the overlay can say why
//! nothing came of the press; nothing else that ends a recording early
//! counts as such a press.

use super::*;

const HOLD: &str = "hold_key:hold_space";

/// A threshold no press in a test reaches, however slow the machine.
const NEVER_REACHED: Duration = Duration::from_secs(30);

/// What the runner was asked to do, in order.
#[derive(Default)]
struct Recorder {
    did: Vec<String>,
    /// The pressed combination is a start shortcut's too ("Auto").
    also_start: bool,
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
    }
    fn held_too_short(&mut self, binding_id: &str) {
        self.did.push(format!("too short {binding_id}"));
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
