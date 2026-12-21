//! DanyWhere: each key's edge is told as settled once the coordinator
//! handled it, with whether a recording starts or runs then
//! ([`EffectRunner::key_edge_settled`]), so that "Forward typed keys" lets
//! out what a press closed in the tap held, where the press began nothing.

use super::super::*;

#[derive(Default)]
struct Recorder {
    settled: Vec<(Instant, bool)>,
    cancelled: usize,
}

impl EffectRunner for Recorder {
    fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        true
    }
    fn stop(&mut self, _binding_id: &str, _hotkey: &str, _end: &EndChoice) {}
    fn discard(&mut self, _binding_id: &str) {}
    fn phase(&mut self, phase: RecordingPhase) {
        if phase == RecordingPhase::Cancelled {
            self.cancelled += 1;
        }
    }
    fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
    fn cancel(&mut self, _cancelling: &Cancelling) {}
    fn roles(&mut self, binding_id: &str) -> crate::start_keys::Roles {
        match binding_id {
            "start_key:start" => crate::start_keys::Roles {
                start: Some(binding_id.to_string()),
                ..Default::default()
            },
            "hold_key:hold" | "hold_key:space" => crate::start_keys::Roles {
                hold: Some(binding_id.to_string()),
                ..Default::default()
            },
            // A key the profile in use starts nothing with.
            _ => crate::start_keys::Roles::default(),
        }
    }
    fn start_secret(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        true
    }
    fn reveal(&mut self, _binding_id: &str) -> bool {
        true
    }
    fn discard_secret(&mut self, _binding_id: &str) {}
    fn key_edge_settled(&mut self, received_at: Instant, recording: bool) {
        self.settled.push((received_at, recording));
    }
}

struct Run {
    runner: Recorder,
    state: CoordinatorState,
    reported: Reported,
}

impl Run {
    fn new() -> Self {
        Self {
            runner: Recorder::default(),
            state: CoordinatorState::new(),
            reported: Reported::default(),
        }
    }

    fn edge(&mut self, binding: &str, is_pressed: bool, at: Instant) {
        let input = InputEvent {
            binding_id: binding.to_string(),
            hotkey_string: "f5".to_string(),
            is_pressed,
            hold_threshold: Duration::from_millis(300),
            external: None,
            received_at: at,
            roles: crate::start_keys::Roles::default(),
        };
        handle_step(
            &mut self.runner,
            &mut self.state,
            &mut self.reported,
            Step::Command(Command::Input(input)),
        );
    }

    fn tap(&mut self, phase: TapThroughPhase, at: Instant) {
        let input = InputEvent {
            binding_id: "hold_key:space".to_string(),
            hotkey_string: "space".to_string(),
            is_pressed: phase == TapThroughPhase::Pressed,
            hold_threshold: Duration::ZERO,
            external: None,
            received_at: at,
            roles: crate::start_keys::Roles::default(),
        };
        handle_step(
            &mut self.runner,
            &mut self.state,
            &mut self.reported,
            Step::Command(Command::TapThrough { input, phase }),
        );
    }
}

#[test]
fn a_start_key_s_press_is_settled_as_recording() {
    let t = Instant::now();
    let mut run = Run::new();
    run.edge("start_key:start", true, t);
    assert_eq!(run.runner.settled, vec![(t, true)]);
}

#[test]
fn a_press_that_starts_nothing_is_settled_without_a_recording() {
    let t = Instant::now();
    let mut run = Run::new();
    run.edge("start_key:elsewhere", true, t);
    assert_eq!(run.runner.settled, vec![(t, false)]);
}

#[test]
fn a_hold_key_released_too_soon_is_dropped_after_its_grace() {
    // The release waits for its grace: the recording still runs when the
    // edge settles, and the grace's step drops it, which "Forward typed
    // keys" hears as a cancel (`Keeper::on_cancelled`).
    let t = Instant::now();
    let mut run = Run::new();
    run.edge("hold_key:hold", true, t);
    let up = t + Duration::from_millis(100);
    run.edge("hold_key:hold", false, up);
    assert_eq!(run.runner.settled, vec![(t, true), (up, true)]);
    std::thread::sleep(Duration::from_millis(100) + RELEASE_GRACE * 2);
    handle_step(
        &mut run.runner,
        &mut run.state,
        &mut run.reported,
        Step::GraceExpired,
    );
    assert_eq!(run.runner.cancelled, 1);
}

#[test]
fn a_tap_through_press_is_settled_at_each_report() {
    let t = Instant::now();
    let mut run = Run::new();
    run.tap(TapThroughPhase::Pressed, t);
    let held = t + Duration::from_millis(300);
    run.tap(TapThroughPhase::Held, held);
    assert_eq!(run.runner.settled, vec![(t, true), (held, true)]);

    let mut run = Run::new();
    run.tap(TapThroughPhase::Pressed, t);
    let tapped = t + Duration::from_millis(80);
    run.tap(TapThroughPhase::Tapped, tapped);
    assert_eq!(run.runner.settled, vec![(t, true), (tapped, false)]);
}

#[test]
fn a_step_of_no_key_settles_nothing() {
    let mut run = Run::new();
    handle_step(
        &mut run.runner,
        &mut run.state,
        &mut run.reported,
        Step::Command(Command::Cancel),
    );
    assert!(run.runner.settled.is_empty());
}
