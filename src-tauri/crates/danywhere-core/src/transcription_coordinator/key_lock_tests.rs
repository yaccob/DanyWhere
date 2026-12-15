//! DanyWhere: which press ends a recording while another app holds the keys
//! (`key_lock`). In a file of its own: `tests.rs` is long enough.

use super::*;

// ---------------------------------------------------------------------
// While another app holds the keys (2026-12-15, question 389): an end
// shortcut doesn't get through, the start shortcut does.
// ---------------------------------------------------------------------

/// A start shortcut's press while an end shortcut doesn't get through.
fn way_out(roles: Roles) -> Roles {
    Roles {
        way_out: true,
        ..roles
    }
}

fn end_of(effect: Option<Effect>) -> Option<EndChoice> {
    match effect {
        Some(Effect::Stop { end, .. }) => Some(end),
        _ => None,
    }
}

#[test]
fn while_an_end_does_not_get_through_the_start_shortcut_ends_inserting_only() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    let second = state.on_input(press(START, way_out(only_start())), t0 + ms(5000));
    assert_eq!(end_of(second), Some(EndChoice::InsertOnly));
}

#[test]
fn an_end_on_the_start_shortcuts_combination_stays_that_end_meanwhile() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    let roles = way_out(roles(Some("start"), None, Some("plain")));
    let second = state.on_input(press(START, roles), t0 + ms(5000));
    assert_eq!(end_of(second), Some(EndChoice::Key("plain".to_string())));
}

#[test]
fn with_every_end_getting_through_the_start_shortcut_ends_nothing() {
    let mut state = CoordinatorState::new();
    let t0 = Instant::now();
    tapped_start(&mut state, t0);
    let second = state.on_input(press(START, only_start()), t0 + ms(5000));
    assert_eq!(second, None);
    assert!(state.is_recording_locked(), "it records on");
}

#[test]
fn without_a_recording_the_way_out_starts_one_as_ever() {
    let mut state = CoordinatorState::new();
    let first = state.on_input(press(START, way_out(only_start())), Instant::now());
    assert!(is_start(first));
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
