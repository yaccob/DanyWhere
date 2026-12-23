//! The "Insert Last Dictation" service ending or starting a recording.
//! In a file of its own: `tests.rs` is long enough.

use super::*;

// ---------------------------------------------------------------------
// DanyWhere: the "Insert Last Dictation" service ends a recording, so it
// can insert the text as soon as it's ready (user, 2026-11-12).
// ---------------------------------------------------------------------

#[test]
fn finish_stops_a_toggle_recording() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_input(toggle_input(false), now),
        Some(Effect::Start { .. })
    ));
    assert_stop_by_no_key(state.on_finish(), BINDING, BINDING);
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn finish_keeps_the_post_process_action_of_the_recording() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_input(toggle_input_for(OTHER_BINDING, false), now),
        Some(Effect::Start { .. })
    ));
    assert_stop_by_no_key(state.on_finish(), OTHER_BINDING, OTHER_BINDING);
}

#[test]
fn finish_stops_a_held_push_to_talk_recording_and_drops_its_release() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_input(ptt_input(true), now),
        Some(Effect::Start { .. })
    ));
    // The key comes up; its release waits out the grace window.
    assert!(state
        .on_input(ptt_input(false), now + Duration::from_millis(500))
        .is_none());
    assert!(state.grace_deadline().is_some());

    assert_stop_by_no_key(state.on_finish(), BINDING, BINDING);
    assert!(
        state.grace_deadline().is_none(),
        "the stopped recording's release must not be resolved again"
    );
    assert!(state.on_grace_expired().is_none());
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn finish_with_post_processing_stops_a_plain_recording_with_post_processing() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_input(toggle_input(false), now),
        Some(Effect::Start { .. })
    ));
    assert_stop_by_no_key(
        state.on_finish_as(Some(EndChoice::Start(OTHER_BINDING.to_string()))),
        BINDING,
        OTHER_BINDING,
    );
    assert_eq!(state.stage, Stage::Processing);
}

#[test]
fn finish_with_post_processing_keeps_a_post_process_recording() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_input(toggle_input_for(OTHER_BINDING, false), now),
        Some(Effect::Start { .. })
    ));
    assert_stop_by_no_key(
        state.on_finish_as(Some(EndChoice::Start(OTHER_BINDING.to_string()))),
        OTHER_BINDING,
        OTHER_BINDING,
    );
}

#[test]
fn finish_with_post_processing_while_idle_does_nothing() {
    let mut state = CoordinatorState::new();
    assert!(state
        .on_finish_as(Some(EndChoice::Start(OTHER_BINDING.to_string())))
        .is_none());
    assert_eq!(state.stage, Stage::Idle);
}

// DanyWhere: the context shortcut and its service are gone (2026-11-15);
// context follows the profile's switch "Send Context" (`send_context`).
const RETIRED_CONTEXT: &str = crate::send_context::RETIRED_BINDING;

#[test]
fn the_retired_context_shortcut_is_no_dictation_binding() {
    assert!(!crate::start_keys::is_dictation_binding(RETIRED_CONTEXT));
}

#[test]
fn a_service_call_while_idle_starts_a_locked_recording() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_start_locked(OTHER_BINDING.to_string(), now),
        Some(Effect::Start { binding_id, .. }) if binding_id == OTHER_BINDING
    ));
    assert!(
        state.is_recording_locked(),
        "the next press of the shortcut must end it"
    );
    // That next press ends it, with the binding that started it.
    assert_stop_by_no_key(state.on_finish(), OTHER_BINDING, OTHER_BINDING);
}

#[test]
fn a_service_start_never_touches_a_running_recording() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    assert!(matches!(
        state.on_input(toggle_input(false), now),
        Some(Effect::Start { .. })
    ));
    assert!(state
        .on_start_locked(OTHER_BINDING.to_string(), now + Duration::from_millis(200))
        .is_none());
    assert_eq!(state.stage, Stage::Recording(BINDING.to_string()));
}

#[test]
fn a_service_start_waits_for_nothing_while_processing() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    drive_into_processing(&mut state, now);
    assert!(state
        .on_start_locked(BINDING.to_string(), now + Duration::from_millis(200))
        .is_none());
    assert_eq!(state.stage, Stage::Processing);
    assert!(
        state.on_processing_finished().is_none(),
        "nothing was remembered to start later"
    );
}

#[test]
fn finish_while_idle_does_nothing() {
    let mut state = CoordinatorState::new();
    assert!(state.on_finish().is_none());
    assert_eq!(state.stage, Stage::Idle);
}

#[test]
fn finish_while_processing_keeps_a_remembered_press() {
    let mut state = CoordinatorState::new();
    let now = Instant::now();
    drive_into_processing(&mut state, now);
    // The user starts the next dictation while this one is transcribing.
    assert!(state
        .on_input(toggle_input(true), now + Duration::from_millis(200))
        .is_none());

    assert!(state.on_finish().is_none());
    assert_eq!(state.stage, Stage::Processing);
    assert!(
        matches!(state.on_processing_finished(), Some(Effect::Start { .. })),
        "the remembered press must still start the next recording"
    );
}
