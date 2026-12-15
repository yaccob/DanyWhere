//! The hold-or-toggle mode and the two legacy modes through the real
//! machine on a synthetic clock. In a file of its own: `tests.rs` is long
//! enough.

use super::*;
/// Hold-or-toggle: a key held past the threshold is push-to-talk — the
/// (deferred) release stops recording.
#[test]
fn hold_or_toggle_long_hold_stops_on_release() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    assert!(matches!(
        state.on_input(input(mode, true), t0),
        Some(Effect::Start { .. })
    ));
    assert!(state.on_input(input(mode, false), t0 + ms(800)).is_none());
    assert!(
        matches!(state.on_grace_expired(), Some(Effect::Stop { .. })),
        "an 800ms hold must stop when its release grace elapses"
    );
    assert_eq!(state.stage, Stage::Processing);
}

/// Hold-or-toggle: a tap keeps recording (locked on); the next press stops.
#[test]
fn hold_or_toggle_tap_locks_recording_until_next_press() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    assert!(matches!(
        state.on_input(input(mode, true), t0),
        Some(Effect::Start { .. })
    ));
    assert!(state.on_input(input(mode, false), t0 + ms(120)).is_none());
    assert!(
        state.on_grace_expired().is_none(),
        "a 120ms tap must not stop recording"
    );
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
    assert!(state.is_locked());

    // Seconds later the user presses again to finish.
    assert!(matches!(
        state.on_input(input(mode, true), t0 + ms(5000)),
        Some(Effect::Stop { .. })
    ));
    assert_eq!(state.stage, Stage::Processing);
    // The release of that stopping press lands in the busy window and is
    // ignored, so nothing is remembered for the drain.
    assert!(state.on_input(input(mode, false), t0 + ms(5080)).is_none());
    assert!(state.on_processing_finished().is_none());
    assert_eq!(state.stage, Stage::Idle);
}

/// Regression for #2089: the first activation after startup blocks the
/// coordinator thread in `Effect::Start` while the microphone initializes
/// (~400ms in the report). A short tap whose release is queued behind
/// that block must still classify as a tap. The loop therefore measures
/// the hold from the sender's `received_at` stamps (edge-to-edge), never
/// from its own dequeue time; this drives the machine with exactly those
/// stamps. Before the fix the release was stamped at dequeue — after the
/// init — so a 150ms tap measured past the 300ms threshold, the
/// just-started recording stopped on the spot, and the transcription
/// came back empty.
#[test]
fn auto_mode_tap_survives_first_activation_start_latency() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    let mut press = input(mode, true);
    press.received_at = t0;
    assert!(matches!(
        state.on_input(press, t0),
        Some(Effect::Start { .. })
    ));

    // The user taps: the key really goes up 150ms in, while the
    // coordinator is still blocked initializing the microphone. The
    // release carries the edge time, not the much later dequeue time.
    let mut release = input(mode, false);
    release.received_at = t0 + ms(150);
    assert!(state.on_input(release, t0 + ms(150)).is_none());
    assert!(
        state.on_grace_expired().is_none(),
        "a 150ms tap measured edge-to-edge must not stop the recording"
    );
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
    assert!(state.is_locked(), "the tap must lock the session on");

    // The next press — long after the drain of that empty start — is what
    // ends the session, per tap semantics.
    let mut stop_press = input(mode, true);
    stop_press.received_at = t0 + ms(5000);
    assert!(matches!(
        state.on_input(stop_press, t0 + ms(5000)),
        Some(Effect::Stop { .. })
    ));
}

/// Hold-or-toggle: a locked session ignores stray releases — only a press
/// ends it.
#[test]
fn hold_or_toggle_locked_session_ignores_release() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    state.on_input(input(mode, true), t0);
    state.on_input(input(mode, false), t0 + ms(100));
    assert!(state.on_grace_expired().is_none());
    assert!(state.is_locked());

    assert!(state.on_input(input(mode, false), t0 + ms(900)).is_none());
    assert!(
        state.grace_deadline().is_none(),
        "no release may be deferred once locked"
    );
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
}

/// Hold-or-toggle: while the key is genuinely held, extra presses do not
/// stop the recording (that is the release's job).
#[test]
fn hold_or_toggle_press_while_held_is_ignored() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    state.on_input(input(mode, true), t0);
    assert!(state.on_input(input(mode, true), t0 + ms(400)).is_none());
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
    assert!(!state.is_locked());
}

/// Hold-or-toggle under X11 auto-repeat: the synthesized release/press
/// pairs must not be misread as taps. The hold is measured from the
/// original key-down to the genuine key-up.
#[test]
fn hold_or_toggle_autorepeat_burst_is_one_long_hold() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    let mut clock = t0;

    assert!(matches!(
        state.on_input(input(mode, true), clock),
        Some(Effect::Start { .. })
    ));
    // ~600ms of auto-repeat pairs a few ms apart.
    for _ in 0..60 {
        clock += ms(5);
        assert!(state.on_input(input(mode, false), clock).is_none());
        clock += ms(5);
        assert!(state.on_input(input(mode, true), clock).is_none());
        assert!(
            state.grace_deadline().is_none(),
            "auto-repeat press must cancel the deferred release"
        );
    }
    assert!(!state.is_locked(), "no tap may be classified mid-burst");

    clock += ms(5);
    assert!(state.on_input(input(mode, false), clock).is_none());
    assert!(
        matches!(state.on_grace_expired(), Some(Effect::Stop { .. })),
        "the genuine release after a ~600ms hold must stop recording"
    );
}

/// Hold-or-toggle: a press remembered during the busy window is measured
/// from the real key-down, so a hold that straddles the drain still counts
/// as a hold when it is released shortly after recording actually starts.
#[test]
fn hold_or_toggle_remembered_press_measures_hold_from_real_key_down() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    // Previous session: hold, release, stop → Processing.
    state.on_input(input(mode, true), t0);
    state.on_input(input(mode, false), t0 + ms(800));
    assert!(matches!(
        state.on_grace_expired(),
        Some(Effect::Stop { .. })
    ));

    // Pressed again while busy; still held when the pipeline drains 700ms later.
    assert!(state.on_input(input(mode, true), t0 + ms(1000)).is_none());
    assert!(matches!(
        state.on_processing_finished(),
        Some(Effect::Start { .. })
    ));
    // Released 100ms after recording began — but 800ms after key-down.
    assert!(state.on_input(input(mode, false), t0 + ms(1800)).is_none());
    assert!(
        matches!(state.on_grace_expired(), Some(Effect::Stop { .. })),
        "held 800ms overall: must stop, not lock"
    );
}

/// Toggle: releases never stop, the next press does. (Toggle is the
/// combined machine with the session locked from the start.)
#[test]
fn toggle_mode_ignores_release_and_stops_on_next_press() {
    let mode = ShortcutActivation::Toggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    assert!(matches!(
        state.on_input(input(mode, true), t0),
        Some(Effect::Start { .. })
    ));
    assert!(state.is_locked());
    assert!(state.on_input(input(mode, false), t0 + ms(100)).is_none());
    assert!(
        state.grace_deadline().is_none(),
        "toggle never defers releases"
    );
    assert!(state.on_input(input(mode, false), t0 + ms(3000)).is_none());
    assert!(matches!(
        state.on_input(input(mode, true), t0 + ms(4000)),
        Some(Effect::Stop { .. })
    ));
}

/// Push-to-talk (a hold shortcut alone): a press shorter than the
/// threshold discards the recording, as a cancel would (2026-11-26,
/// question 3 a); there is no tap-to-lock in this mode.
#[test]
fn push_to_talk_short_press_discards_the_recording() {
    let mode = ShortcutActivation::PushToTalk;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    assert!(matches!(
        state.on_input(input(mode, true), t0),
        Some(Effect::Start { .. })
    ));
    assert!(state.on_input(input(mode, false), t0 + ms(40)).is_none());
    assert!(matches!(
        state.on_grace_expired(),
        Some(Effect::Discard { .. })
    ));
    assert_eq!(state.stage, Stage::Idle);
}

/// Cancel (Escape) during a locked hold-or-toggle session resets cleanly so
/// the next press starts a fresh recording rather than stopping a dead one.
#[test]
fn hold_or_toggle_cancel_clears_locked_session() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    state.on_input(input(mode, true), t0);
    state.on_input(input(mode, false), t0 + ms(100));
    assert!(state.on_grace_expired().is_none());
    assert!(state.is_locked());

    state.on_cancel(true);
    assert_eq!(state.stage, Stage::Idle);
    assert!(!state.is_locked());
    assert!(matches!(
        state.on_input(input(mode, true), t0 + ms(2000)),
        Some(Effect::Start { .. })
    ));
}

/// A press of the held key's own combination while it is held is a
/// repeat, whatever lists its combination is in by now (the profile may
/// have changed meanwhile); its release ends the recording.
#[test]
fn a_press_of_the_held_key_is_a_repeat_whatever_its_lists_are_now() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();

    state.on_input(input(ShortcutActivation::HoldOrToggle, true), t0);
    assert!(!state.is_locked());
    assert!(state
        .on_input(input(ShortcutActivation::Toggle, true), t0 + ms(2000))
        .is_none());
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
}

// Hold-vs-tap classification while the previous transcription is busy.
fn hold_or_toggle_into_processing(state: &mut CoordinatorState, t0: Instant) {
    let mode = ShortcutActivation::HoldOrToggle;
    assert!(matches!(
        state.on_input(input(mode, true), t0),
        Some(Effect::Start { .. })
    ));
    assert!(state.on_input(input(mode, false), t0 + ms(800)).is_none());
    assert!(matches!(
        state.on_grace_expired(),
        Some(Effect::Stop { .. })
    ));
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn hold_or_toggle_tap_during_processing_queues_locked_start() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    hold_or_toggle_into_processing(&mut state, t0);

    assert!(state.on_input(input(mode, true), t0 + ms(1000)).is_none());
    assert!(state.on_input(input(mode, false), t0 + ms(1100)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert!(state.is_locked(), "a busy tap should queue a locked start");
    assert!(matches!(
        state.on_processing_finished(),
        Some(Effect::Start { .. })
    ));
    assert!(state.is_locked());
}

#[test]
fn hold_or_toggle_completed_hold_during_processing_nets_noop() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    hold_or_toggle_into_processing(&mut state, t0);

    assert!(state.on_input(input(mode, true), t0 + ms(1000)).is_none());
    assert!(state.on_input(input(mode, false), t0 + ms(1600)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert!(!state.is_locked());

    assert!(
        state.on_processing_finished().is_none(),
        "a 600ms hold that ended before the drain has nothing left to start"
    );
    assert_eq!(state.stage, Stage::Idle);
}

#[test]
fn hold_or_toggle_two_taps_during_processing_net_noop() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    hold_or_toggle_into_processing(&mut state, t0);

    assert!(state.on_input(input(mode, true), t0 + ms(1000)).is_none());
    assert!(state.on_input(input(mode, false), t0 + ms(1100)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert!(state.is_locked());

    assert!(state.on_input(input(mode, true), t0 + ms(1500)).is_none());
    assert!(
        !state.is_locked(),
        "the second tap's press forgets the queued tap"
    );
    assert!(state.on_input(input(mode, false), t0 + ms(1600)).is_none());
    assert!(state.grace_deadline().is_none());

    assert!(state.on_processing_finished().is_none());
    assert_eq!(state.stage, Stage::Idle);
}

#[test]
fn ptt_tap_inside_busy_window_nets_noop() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    hold_or_toggle_into_processing(&mut state, t0);

    assert!(state.on_input(ptt_input(true), t0 + ms(1000)).is_none());
    assert!(state.on_input(ptt_input(false), t0 + ms(1040)).is_none());
    assert!(state.on_grace_expired().is_none());
    assert!(state.on_processing_finished().is_none());
}

/// The pipeline drains inside the 50ms grace of a busy tap: recording
/// starts first (unlocked, from the real key-down), and the grace then
/// resolves against the live recording, locking it as the tap it was.
#[test]
fn hold_or_toggle_drain_inside_busy_release_grace_still_classifies_tap() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    hold_or_toggle_into_processing(&mut state, t0);

    assert!(state.on_input(input(mode, true), t0 + ms(1000)).is_none());
    assert!(state.on_input(input(mode, false), t0 + ms(1100)).is_none());
    assert!(matches!(
        state.on_processing_finished(),
        Some(Effect::Start { .. })
    ));
    assert!(!state.is_locked());

    assert!(state.on_grace_expired().is_none());
    assert!(state.is_locked(), "the deferred 100ms release is a tap");
}

/// X11 auto-repeat while busy, key still held at the drain: recording
/// starts measured from the first press, not from the last synthesized
/// press before the drain. Released 400ms after the real key-down but
/// only ~100ms after the drain — a hold, so it must stop rather than lock.
#[test]
fn hold_or_toggle_autorepeat_burst_straddling_drain_measures_from_first_press() {
    let mode = ShortcutActivation::HoldOrToggle;
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    hold_or_toggle_into_processing(&mut state, t0);

    let mut clock = t0 + ms(1000);
    assert!(state.on_input(input(mode, true), clock).is_none());
    for _ in 0..30 {
        clock += ms(5);
        assert!(state.on_input(input(mode, false), clock).is_none());
        clock += ms(5);
        assert!(state.on_input(input(mode, true), clock).is_none());
        assert!(state.grace_deadline().is_none());
    }

    // Drain at ~t0 + 1300ms with the key still down.
    assert!(matches!(
        state.on_processing_finished(),
        Some(Effect::Start { .. })
    ));
    assert!(!state.is_locked());

    for _ in 0..10 {
        clock += ms(5);
        assert!(state.on_input(input(mode, false), clock).is_none());
        clock += ms(5);
        assert!(state.on_input(input(mode, true), clock).is_none());
    }
    assert_eq!(clock, t0 + ms(1400));
    assert!(state.on_input(input(mode, false), clock).is_none());
    assert!(
        matches!(state.on_grace_expired(), Some(Effect::Stop { .. })),
        "held 400ms since the real key-down: must stop, not lock"
    );
    assert_eq!(state.stage, Stage::Processing);
}
