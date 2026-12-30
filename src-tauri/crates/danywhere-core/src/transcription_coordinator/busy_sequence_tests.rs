//! Whole event sequences through the real machine: X11's auto-repeat
//! while a hold shortcut is held, and the ways of a press while the
//! pipeline is busy and of a cancel. In a file of its own: `tests.rs` is
//! long enough.

use super::*;

// ---------------------------------------------------------------------
// Sequence-level regression coverage for issue #1539.
//
// Under X11 key auto-repeat, holding a push-to-talk key does not emit one
// long press. It emits the initial press followed by a stream of
// synthesized release/press pairs, then a single genuine release on key-up.
// Before the fix, every synthesized release passed straight through and
// stopped recording, so holding the key "rapidly toggled" recording on and
// off. The fix defers each release for a short grace window and cancels it
// when the matching auto-repeat press arrives.
//
// The unit tests above assert the classifiers in isolation. The harness
// below drives the real `CoordinatorState` through whole event sequences
// — the same `on_input` / `on_grace_expired` handlers the coordinator
// thread runs — so a burst can be exercised deterministically without a
// Tauri AppHandle or real timers, and the tests can never drift from the
// production transitions.
// ---------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Ev {
    /// A key-down event (real initial press or a synthesized auto-repeat press).
    Press,
    /// A key-up event (synthesized auto-repeat release or the genuine key-up).
    Release,
    /// The `RELEASE_GRACE` window elapsed with no cancelling press arriving.
    Grace,
}

struct DriveResult {
    starts: u32,
    stops: u32,
    stage: Stage,
}

/// Feeds an event sequence to a real [`CoordinatorState`] the way the
/// coordinator thread would; effects are counted instead of executed.
fn drive(events: &[Ev]) -> DriveResult {
    let mut state = CoordinatorState::new();
    let mut clock = Instant::now();
    let mut starts = 0u32;
    let mut stops = 0u32;

    for ev in events {
        // Auto-repeat events arrive a few ms apart, well inside DEBOUNCE.
        clock += Duration::from_millis(5);

        let effect = match ev {
            Ev::Grace => state.on_grace_expired(),
            Ev::Press | Ev::Release => state.on_input(ptt_input(matches!(ev, Ev::Press)), clock),
        };
        match effect {
            Some(Effect::Start { .. }) => starts += 1,
            Some(Effect::Stop { .. }) => stops += 1,
            Some(
                Effect::Discard { .. }
                | Effect::BeginInstruction { .. }
                | Effect::StartInstruction { .. }
                | Effect::StartSecret { .. }
                | Effect::Reveal { .. }
                | Effect::DiscardSecret { .. }
                | Effect::PressKeys { .. }
                | Effect::TellStartHeld { .. }
                | Effect::Cancel(_),
            )
            | None => {}
        }
    }

    DriveResult {
        starts,
        stops,
        stage: state.stage,
    }
}

/// Initial press plus several synthesized release/press pairs, as X11 emits
/// while a push-to-talk key is held down.
fn autorepeat_burst() -> Vec<Ev> {
    let mut events = vec![Ev::Press];
    for _ in 0..6 {
        events.push(Ev::Release);
        events.push(Ev::Press);
    }
    events
}

/// Regression for #1539: a burst of X11 auto-repeat release/press pairs must
/// not stop recording. Before the fix the first synthesized release stopped
/// recording immediately (stops == 1, stage left Recording), which produced
/// the rapid on/off toggling. With the fix the releases are coalesced and
/// recording stays continuously active for the whole burst.
#[test]
fn x11_autorepeat_burst_does_not_toggle_recording() {
    let result = drive(&autorepeat_burst());
    assert_eq!(result.starts, 1, "recording should start exactly once");
    assert_eq!(
        result.stops, 0,
        "synthesized auto-repeat releases must not stop recording mid-burst"
    );
    assert_eq!(
        result.stage,
        Stage::Recording(BINDING.to_string()),
        "recording must remain active across the entire auto-repeat burst"
    );
}

/// Complements the burst test: once the key is genuinely released and the
/// grace window elapses with no re-press, recording stops exactly once. This
/// proves the debounce only coalesces synthesized releases and does not wedge
/// the coordinator or swallow the real key-up.
#[test]
fn genuine_release_after_grace_stops_recording_once() {
    let mut events = autorepeat_burst();
    events.push(Ev::Release); // genuine key-up
    events.push(Ev::Grace); // grace window elapses, no cancelling press
    let result = drive(&events);
    assert_eq!(result.starts, 1, "recording should start exactly once");
    assert_eq!(
        result.stops, 1,
        "a genuine release should stop recording exactly once"
    );
    assert_eq!(result.stage, Stage::Processing);
}

// ---------------------------------------------------------------------
// Sequence-level coverage of the busy-pipeline and cancel paths, driven
// through the real machine.
// ---------------------------------------------------------------------

/// PTT press while the pipeline is busy is remembered and starts recording
/// once the pipeline drains.
#[test]
fn press_during_processing_starts_after_drain() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();

    let effect = state.on_input(ptt_input(true), now);
    assert!(matches!(effect, Some(Effect::Start { .. })));

    let effect = state.on_input(ptt_input(false), now + Duration::from_millis(100));
    assert!(effect.is_none(), "release should be deferred, not fired");

    let effect = state.on_grace_expired();
    assert!(matches!(effect, Some(Effect::Stop { .. })));

    let effect = state.on_input(ptt_input(true), now + Duration::from_millis(200));
    assert!(effect.is_none(), "busy pipeline must remember, not start");

    let effect = state.on_processing_finished();
    assert!(
        matches!(effect, Some(Effect::Start { .. })),
        "remembered press should start once the pipeline drains"
    );
}

/// Two toggle presses inside one busy window net to no-op: nothing starts
/// when the pipeline drains (toggle parity).
#[test]
fn toggle_presses_during_processing_net_noop_after_drain() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();

    let effect = state.on_input(ptt_input(true), now);
    assert!(matches!(effect, Some(Effect::Start { .. })));
    let effect = state.on_input(ptt_input(false), now + Duration::from_millis(100));
    assert!(effect.is_none());
    let effect = state.on_grace_expired();
    assert!(matches!(effect, Some(Effect::Stop { .. })));

    let toggle = |state: &mut CoordinatorState, at: Instant| {
        state.on_input(
            InputEvent {
                received_at: at,
                ..remote_input(BINDING)
            },
            at,
        )
    };

    let effect = toggle(&mut state, now + Duration::from_millis(200));
    assert!(effect.is_none());
    let effect = toggle(&mut state, now + Duration::from_millis(300));
    assert!(effect.is_none());

    let effect = state.on_processing_finished();
    assert!(
        effect.is_none(),
        "even number of busy toggle presses must not start recording"
    );
    assert_eq!(state.stage, Stage::Idle);
}

/// Cancel while processing abandons a remembered press: the pipeline drains
/// to idle and nothing starts.
#[test]
fn cancel_during_processing_drops_remembered_press() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();

    let effect = state.on_input(ptt_input(true), now);
    assert!(matches!(effect, Some(Effect::Start { .. })));
    let effect = state.on_input(ptt_input(false), now + Duration::from_millis(100));
    assert!(effect.is_none());
    let effect = state.on_grace_expired();
    assert!(matches!(effect, Some(Effect::Stop { .. })));

    let effect = state.on_input(ptt_input(true), now + Duration::from_millis(200));
    assert!(effect.is_none());

    state.on_cancel();
    assert_eq!(
        state.stage,
        Stage::Processing,
        "cancel must not reset mid-processing — the pipeline still finishes"
    );

    let effect = state.on_processing_finished();
    assert!(
        effect.is_none(),
        "cancelled session must not spawn a deferred recording"
    );
    assert_eq!(state.stage, Stage::Idle);
}

/// Only one press can be pending. Once a binding has claimed it, a toggle
/// for a different binding is ignored (as it is while recording) instead of
/// replacing the remembered press, so the pending binding's parity holds:
/// two transcribe toggles still net to no-op.
#[test]
fn different_binding_does_not_replace_pending_press() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    drive_into_processing(&mut state, now);

    let at = |ms| now + Duration::from_millis(ms);
    assert!(state.on_input(toggle_input(true), at(200)).is_none());
    assert!(state
        .on_input(toggle_input_for(OTHER_BINDING, true), at(300))
        .is_none());
    assert!(state.on_input(toggle_input(true), at(400)).is_none());

    let effect = state.on_processing_finished();
    assert!(
        effect.is_none(),
        "two transcribe toggles net to no-op; the ignored post-process toggle must not start"
    );
    assert_eq!(state.stage, Stage::Idle);
}

/// The binding that claimed the pending press is the one that starts on
/// drain, regardless of other bindings toggled in between.
#[test]
fn drain_starts_the_pending_binding_not_a_later_one() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    drive_into_processing(&mut state, now);

    let at = |ms| now + Duration::from_millis(ms);
    assert!(state.on_input(toggle_input(true), at(200)).is_none());
    assert!(state
        .on_input(toggle_input_for(OTHER_BINDING, true), at(300))
        .is_none());

    match state.on_processing_finished() {
        Some(Effect::Start { binding_id, .. }) => assert_eq!(binding_id, BINDING),
        other => panic!("expected Start for '{BINDING}', got {other:?}"),
    }
}
