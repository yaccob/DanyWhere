use super::*;

const HOLD: &str = "hold_key:hold_space";

/// A report on hold shortcut `binding`'s tap-through press; it is a hold
/// shortcut only, and `end` is the end shortcut with its combination.
fn tap(binding: &str, phase: TapThroughPhase, end: Option<&str>) -> InputEvent {
    InputEvent {
        binding_id: binding.to_string(),
        hotkey_string: "space".to_string(),
        is_pressed: phase == TapThroughPhase::Pressed,
        hold_threshold: Duration::ZERO,
        external: None,
        received_at: Instant::now(),
        roles: crate::start_keys::Roles {
            start: None,
            hold: Some(binding.to_string()),
            end: end.map(str::to_string),
            instruction: None,
            way_out: false,
        },
    }
}

fn report(state: &mut CoordinatorState, phase: TapThroughPhase) -> Option<Effect> {
    state.on_tap_through(tap(HOLD, phase, None), phase, Instant::now())
}

fn held_end() -> EndChoice {
    EndChoice::Held(HOLD.to_string())
}

#[test]
fn a_tap_through_press_starts_the_recording_secretly() {
    let mut state = CoordinatorState::new();
    assert_eq!(
        report(&mut state, TapThroughPhase::Pressed),
        Some(Effect::StartSecret {
            binding_id: HOLD.to_string(),
            hotkey_string: "space".to_string(),
        })
    );
    assert_eq!(state.stage, Stage::Recording(HOLD.to_string()));
    assert!(!state.tap_through_paused(), "nothing shows yet");
}

#[test]
fn the_hold_reveals_the_secret_recording() {
    let mut state = CoordinatorState::new();
    report(&mut state, TapThroughPhase::Pressed);
    assert_eq!(
        report(&mut state, TapThroughPhase::Held),
        Some(Effect::Reveal {
            binding_id: HOLD.to_string()
        })
    );
    assert!(state.tap_through_paused(), "the recording shows");
    // A second report of the hold changes nothing.
    assert_eq!(report(&mut state, TapThroughPhase::Held), None);
}

#[test]
fn a_tap_drops_the_secret_recording_without_a_trace() {
    let mut state = CoordinatorState::new();
    report(&mut state, TapThroughPhase::Pressed);
    assert_eq!(
        report(&mut state, TapThroughPhase::Tapped),
        Some(Effect::DiscardSecret {
            binding_id: HOLD.to_string()
        })
    );
    assert_eq!(state.stage, Stage::Idle);
    assert!(state.hold.is_none());
}

#[test]
fn the_release_of_a_hold_ends_at_once_with_the_hold_shortcut() {
    // The library decided it was a hold: however soon the release comes,
    // no threshold here turns it into a discard, and no grace window
    // delays it.
    let mut state = CoordinatorState::new();
    report(&mut state, TapThroughPhase::Pressed);
    report(&mut state, TapThroughPhase::Held);
    assert_eq!(
        report(&mut state, TapThroughPhase::Released),
        Some(Effect::Stop {
            binding_id: HOLD.to_string(),
            hotkey_string: "space".to_string(),
            end: held_end(),
        })
    );
    assert_eq!(state.stage, Stage::Processing);
    assert!(!state.tap_through_paused());
}

#[test]
fn a_press_while_busy_is_remembered_and_a_tap_forgets_it() {
    let mut state = CoordinatorState::new();
    state.stage = Stage::Processing;
    assert_eq!(report(&mut state, TapThroughPhase::Pressed), None);
    assert!(state.pending_press.is_some());
    assert_eq!(report(&mut state, TapThroughPhase::Tapped), None);
    assert!(state.pending_press.is_none(), "typing on during processing");
    assert_eq!(state.on_processing_finished(), None);
}

#[test]
fn a_press_held_while_busy_starts_visibly_when_the_pipeline_drains() {
    let mut state = CoordinatorState::new();
    state.stage = Stage::Processing;
    report(&mut state, TapThroughPhase::Pressed);
    report(&mut state, TapThroughPhase::Held);
    assert_eq!(
        state.on_processing_finished(),
        Some(Effect::Start {
            binding_id: HOLD.to_string(),
            hotkey_string: "space".to_string(),
        })
    );
    assert!(state.tap_through_paused());
}

#[test]
fn a_press_not_yet_held_when_the_pipeline_drains_starts_secretly() {
    let mut state = CoordinatorState::new();
    state.stage = Stage::Processing;
    report(&mut state, TapThroughPhase::Pressed);
    assert_eq!(
        state.on_processing_finished(),
        Some(Effect::StartSecret {
            binding_id: HOLD.to_string(),
            hotkey_string: "space".to_string(),
        })
    );
    assert!(!state.tap_through_paused());
    assert_eq!(
        report(&mut state, TapThroughPhase::Held),
        Some(Effect::Reveal {
            binding_id: HOLD.to_string()
        })
    );
}

#[test]
fn during_a_shown_recording_a_press_goes_the_way_of_any_press() {
    // Tap-through is paused then: the press is the shortcut's, here the end
    // shortcut with its combination.
    let mut state = CoordinatorState::new();
    let start = InputEvent {
        binding_id: "start_key:start".to_string(),
        hotkey_string: "ctrl+space".to_string(),
        is_pressed: true,
        hold_threshold: Duration::from_millis(300),
        external: None,
        received_at: Instant::now(),
        roles: crate::start_keys::Roles {
            start: Some("start".to_string()),
            ..Default::default()
        },
    };
    assert!(matches!(
        state.on_input(start, Instant::now()),
        Some(Effect::Start { .. })
    ));
    assert!(state.tap_through_paused());
    let press = tap(HOLD, TapThroughPhase::Pressed, Some("end_send"));
    // Later than the start's press, past the debounce.
    let later = Instant::now() + Duration::from_millis(200);
    assert_eq!(
        state.on_tap_through(press, TapThroughPhase::Pressed, later),
        Some(Effect::Stop {
            binding_id: "start_key:start".to_string(),
            hotkey_string: "space".to_string(),
            end: EndChoice::Key("end_send".to_string()),
        })
    );
    // Its hold and release then mean nothing more.
    assert_eq!(report(&mut state, TapThroughPhase::Held), None);
    assert_eq!(report(&mut state, TapThroughPhase::Released), None);
}

/// Records what the coordinator thread asked of it.
#[derive(Default)]
struct Recorder {
    did: Vec<String>,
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
    fn phase(&mut self, phase: RecordingPhase) {
        self.did.push(format!("phase {phase:?}"));
    }
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase) {
        if let Some(paused) = PhaseChange::between(from, to).recording_shown {
            self.did.push(format!("paused {paused}"));
        }
    }
    fn cancel(&mut self, _cancelling: &Cancelling) {
        self.did.push("cancel".to_string());
    }
    fn roles(&mut self, binding_id: &str) -> crate::start_keys::Roles {
        crate::start_keys::Roles {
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

fn step(
    runner: &mut Recorder,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    phase: TapThroughPhase,
) {
    let input = tap(HOLD, phase, None);
    handle_step(
        runner,
        state,
        reported,
        Step::Command(Command::TapThrough { input, phase }),
    );
}

#[test]
fn the_thread_runs_the_effects_and_pauses_tap_through_while_the_recording_shows() {
    let mut runner = Recorder::default();
    let mut state = CoordinatorState::new();
    let mut reported = Reported::default();
    for phase in [
        TapThroughPhase::Pressed,
        TapThroughPhase::Held,
        TapThroughPhase::Released,
    ] {
        step(&mut runner, &mut state, &mut reported, phase);
    }
    assert_eq!(
        runner.did,
        vec![
            format!("secret {HOLD}"),
            format!("reveal {HOLD}"),
            "phase Started".to_string(),
            "paused true".to_string(),
            format!("stop {HOLD}"),
            "phase Stopped".to_string(),
            "paused false".to_string(),
        ]
    );
}

#[test]
fn the_thread_drops_a_tapped_secret_recording_without_a_phase() {
    let mut runner = Recorder::default();
    let mut state = CoordinatorState::new();
    let mut reported = Reported::default();
    step(
        &mut runner,
        &mut state,
        &mut reported,
        TapThroughPhase::Pressed,
    );
    step(
        &mut runner,
        &mut state,
        &mut reported,
        TapThroughPhase::Tapped,
    );
    assert_eq!(
        runner.did,
        vec![format!("secret {HOLD}"), format!("drop {HOLD}")]
    );
}
