//! DanyWhere: an update's install holds new starts off for the moment the
//! process ends (`PhaseBoard::hold_starts_if_idle`): a press then starts
//! nothing, is told as held, and the coordinator stays idle.

use super::*;

#[test]
fn a_press_while_starts_are_held_starts_nothing_and_says_why() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    let board = run.coordinator.phase_board();
    assert!(board.hold_starts_if_idle(), "idle: the install may hold");
    run.toggle_press();
    assert_eq!(
        run.next(2),
        vec![
            Did::Held {
                binding: TRANSCRIBE.into(),
            },
            Did::Phase(RecordingPhase::StartFailed),
        ]
    );
    assert_eq!(run.settled_phase(), DictationPhase::Idle);
    assert!(run.phases().is_empty(), "nothing was published");
    assert_eq!(board.start(), 0, "no start counted");

    board.release_starts();
    run.toggle_press();
    let did = run.next(2);
    assert_eq!(did.first(), Some(&Did::Start(TRANSCRIBE.into())), "{did:?}");
}

#[test]
fn a_running_dictation_is_not_held_and_the_next_start_goes_on() {
    let run = running(&[(TRANSCRIBE, "send")], &[]);
    let board = run.coordinator.phase_board();
    run.toggle_press();
    run.next(4);
    assert!(
        !board.hold_starts_if_idle(),
        "a recording runs: nothing is held"
    );
    run.coordinator.finish_with_end_key("send");
    run.next(3);
    run.flow_finished();
    assert_eq!(run.settled_phase(), DictationPhase::Idle);
    assert!(!board.starts_held());
    run.toggle_press();
    let did = run.next(2);
    assert_eq!(did.first(), Some(&Did::Start(TRANSCRIBE.into())), "{did:?}");
}

/// A hold shortcut's tap-through press shows nothing until it turns out a
/// hold: held off, it is told at the hold, so the person doesn't speak into
/// nothing, and a tap, which went to the app in front, says nothing.
#[test]
fn a_hold_shortcuts_secret_start_is_held_and_told_only_once_it_is_a_hold() {
    let run = running(&[], &[]);
    *run.mode
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = ShortcutActivation::PushToTalk;
    let board = run.coordinator.phase_board();
    assert!(board.hold_starts_if_idle());

    run.coordinator
        .send_tap_through(TRANSCRIBE, "space", TapThroughPhase::Pressed);
    run.coordinator
        .send_tap_through(TRANSCRIBE, "space", TapThroughPhase::Held);
    assert_eq!(
        run.next(1),
        vec![Did::Held {
            binding: TRANSCRIBE.into(),
        }],
        "told at the hold"
    );
    run.coordinator
        .send_tap_through(TRANSCRIBE, "space", TapThroughPhase::Released);
    assert_eq!(run.next(0), vec![], "nothing more at the release");
    assert_eq!(run.settled_phase(), DictationPhase::Idle);
    assert!(run.phases().is_empty());

    run.coordinator
        .send_tap_through(TRANSCRIBE, "space", TapThroughPhase::Pressed);
    run.coordinator
        .send_tap_through(TRANSCRIBE, "space", TapThroughPhase::Tapped);
    assert_eq!(run.next(0), vec![], "a tap says nothing");
    assert!(run.phases().is_empty(), "a tap says nothing");
}

#[test]
fn the_board_holds_only_while_idle_and_a_start_wins_the_moment_before() {
    let board = PhaseBoard::default();
    board.publish(DictationPhase::Starting);
    assert!(!board.hold_starts_if_idle(), "a start came first");
    board.publish(DictationPhase::Idle);
    assert!(board.hold_starts_if_idle());
    assert!(!board.claim_start(DictationPhase::Starting));
    assert_eq!(board.now(), DictationPhase::Idle);
    board.release_starts();
    assert!(board.claim_start(DictationPhase::Starting));
    assert_eq!(
        board.now_in_start(),
        (DictationPhase::Starting, 2),
        "its second start"
    );
}
