//! The key that ended a recording is still down: what its release does, by
//! the whole way of the app ([`Desk`]), also where it comes while the
//! dictation is worked on. With either run deciding: the coordinator with the
//! workflow as the file has it, and the run by the rules with the complete
//! one, which has a circle that waits for that release (`workflow::complete`).
//!
//! The tests that should panic say what the coordinator doesn't do: a start at
//! a release is lost while a dictation is worked on, and the workflow then
//! stays where it is with no key registered. The run by the rules does it.

use super::workflow_states::{
    doing, edited, ending, everywhere, exit, factory, known, Desk, Factory, REST_, SWITCH, THREE,
    TWO, WORK,
};
use super::{Command, DecidedBy};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::complete::testing::{switched_off, switched_on};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{Action, On, REST};

const STARTS: &str = "start_recording";
const ENDS: &str = "ctrl+f8";
/// What a test whose start is missing says.
const NOT_STARTED: &str = "no recording starts";
const FOUR: Target = Target::New(3);
const FIVE: Target = Target::New(4);
const SIX: Target = Target::New(5);

/// What the desk did since asked last, a recording's stop by that alone.
fn did(desk: &mut Desk) -> Vec<String> {
    let first = |what: String| what.split(' ').next().unwrap_or_default().to_string();
    desk.did().into_iter().map(first).collect()
}

/// Runs `play` in the workflow `edits` make of the factory's, on every system
/// and library: as the file has it with the coordinator deciding, or completed
/// as it is read with the rules deciding (`rules`).
fn played(
    rules: bool,
    edits: impl Fn(&Factory) -> Vec<Edit>,
    play: impl Fn(&dyn Fn() -> Desk, &Factory, &str),
) {
    everywhere(|platform, library, name| {
        let (known, settings) = switched_off(|| {
            let settings = factory(platform, library);
            let known = known(&settings, platform);
            let edits = edits(&known);
            let settings = match edits.is_empty() {
                true => settings,
                false => edited(&settings, DEFAULT_PROFILE_ID, edits, platform),
            };
            (known, settings)
        });
        let desk = || {
            let desk = Desk::new(&settings, platform, library);
            let mut desk = match rules {
                true => desk.by_rules(),
                false => desk.by_the_older_way(),
            };
            desk.busy = true;
            desk
        };
        match rules {
            true => switched_on(|| play(&desk, &known, name)),
            false => switched_off(|| play(&desk, &known, name)),
        }
    });
}

/// Ends the recording by pressing `keys` and lets go of them before or after
/// the dictation is worked on.
fn ends(desk: &mut Desk, keys: &str, released_at_work: bool) {
    desk.press(keys);
    if released_at_work {
        desk.release(keys);
        desk.finish();
    } else {
        desk.finish();
        desk.release(keys);
    }
}

fn the_factory_s_key_starts_again(rules: bool, released_at_work: bool) {
    played(
        rules,
        |_| Vec::new(),
        |desk, known, name| {
            let mut desk = desk();
            for round in 0..3 {
                desk.tap(&known.key);
                assert!(desk.records(), "{name}, {round}: {NOT_STARTED}");
                ends(&mut desk, &known.key, released_at_work);
                assert_eq!(
                    did(&mut desk),
                    [STARTS, "stop_recording"],
                    "{name}, {round}"
                );
            }
            assert_eq!(desk.circle(), REST, "{name}");
            assert_eq!(desk.differed(), 0, "{name}");
        },
    );
}

#[test]
fn the_factory_s_key_starts_again_whenever_the_last_end_s_release_came() {
    the_factory_s_key_starts_again(false, false);
    the_factory_s_key_starts_again(false, true);
}

#[test]
fn the_complete_workflow_s_key_starts_again_let_go_of_after_the_work() {
    the_factory_s_key_starts_again(true, false);
}

#[test]
fn the_complete_workflow_s_key_starts_again_let_go_of_during_the_work() {
    the_factory_s_key_starts_again(true, true);
}

/// While the key that ended the recording is down, another one starts.
fn another_start_key_works_at_once(rules: bool) {
    let edits = |known: &Factory| {
        vec![doing(
            exit(REST_, On::Press, ENDS, Target::Circle(known.free)),
            &[Action::StartRecording],
        )]
    };
    played(rules, edits, |desk, known, name| {
        let mut desk = desk();
        desk.tap(&known.key);
        desk.press(&known.key);
        desk.finish();
        assert_eq!(did(&mut desk), [STARTS, "stop_recording"], "{name}");
        desk.press(ENDS);
        assert!(desk.records(), "{name}: {NOT_STARTED}");
        desk.release(&known.key);
        desk.release(ENDS);
        assert_eq!(did(&mut desk), [STARTS], "{name}");
        assert!(desk.records(), "{name}");
    });
}

#[test]
fn another_start_key_works_at_once_while_the_key_that_ended_is_down() {
    another_start_key_works_at_once(false);
}

#[test]
fn another_start_key_works_at_once_with_the_complete_workflow_too() {
    another_start_key_works_at_once(true);
}

/// ⌃F9 pressed and let go of leads to a circle in which `ENDS` starts and
/// ends, each let go of in a circle of its own, as the page draws it now.
fn dictates_there(known: &Factory) -> Vec<Edit> {
    vec![
        exit(REST_, On::Press, SWITCH, TWO),
        exit(TWO, On::Release, SWITCH, THREE),
        doing(
            exit(THREE, On::Press, ENDS, FOUR),
            &[Action::StartRecording],
        ),
        exit(FOUR, On::Release, ENDS, FIVE),
        ending(FIVE, ENDS, SIX, &known.end),
        exit(SIX, On::Release, ENDS, THREE),
        exit(THREE, On::Press, SWITCH, Target::New(6)),
        exit(Target::New(6), On::Release, SWITCH, REST_),
    ]
}

#[test]
fn a_circle_of_its_own_dictates_twice_with_the_release_behind_the_end_drawn() {
    dictates_twice_there(false);
}

#[test]
fn a_circle_of_its_own_dictates_twice_by_the_rules() {
    dictates_twice_there(true);
}

fn dictates_twice_there(rules: bool) {
    played(rules, dictates_there, |desk, _, name| {
        for released_at_work in [false, true] {
            let mut desk = desk();
            desk.tap(SWITCH);
            let there = desk.circle();
            assert_ne!(there, REST, "{name}");
            for round in 0..2 {
                desk.tap(ENDS);
                assert!(desk.records(), "{name}, {round}: {NOT_STARTED}");
                ends(&mut desk, ENDS, released_at_work);
                assert_eq!(
                    did(&mut desk),
                    [STARTS, "stop_recording"],
                    "{name}, {round}"
                );
                assert_eq!(desk.circle(), there, "{name}, {round}");
            }
            desk.tap(SWITCH);
            assert_eq!(desk.circle(), REST, "{name}");
            assert_eq!(desk.differed(), 0, "{name}");
        }
    });
}

/// The press of `ENDS` ends the recording, its release starts the next.
fn starts_the_next(known: &Factory) -> Vec<Edit> {
    vec![
        ending(Target::Circle(known.free), ENDS, TWO, &known.end),
        doing(
            exit(TWO, On::Release, ENDS, THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, &known.key, REST_, &known.end),
    ]
}

/// `ENDS` ended a recording and went up while the dictation is worked on.
fn let_go_of_at_work(rules: bool, play: impl Fn(&mut Desk, &Factory, &str)) {
    played(rules, starts_the_next, |desk, known, name| {
        let mut desk = desk();
        desk.tap(&known.key);
        desk.press(ENDS);
        assert_eq!(did(&mut desk), [STARTS, "stop_recording"], "{name}");
        desk.release(ENDS);
        desk.reached();
        play(&mut desk, known, name);
    });
}

/// The dictation is done, and the recording the release asked for runs.
fn starts_now(desk: &mut Desk, name: &str) {
    assert_eq!(did(desk), Vec::<String>::new(), "{name}: before its turn");
    desk.finish();
    assert!(desk.records(), "{name}: {NOT_STARTED}");
    assert_eq!(did(desk), [STARTS], "{name}");
}

#[test]
fn a_release_with_a_step_behind_an_end_does_it_after_the_work() {
    a_release_after_the_work_does_its_step(false);
}

#[test]
fn a_release_with_a_step_behind_an_end_does_it_after_the_work_by_the_rules() {
    a_release_after_the_work_does_its_step(true);
}

fn a_release_after_the_work_does_its_step(rules: bool) {
    played(rules, starts_the_next, |desk, known, name| {
        let mut desk = desk();
        desk.tap(&known.key);
        ends(&mut desk, ENDS, false);
        assert_eq!(did(&mut desk), [STARTS, "stop_recording", STARTS], "{name}");
        assert!(desk.records(), "{name}");
    });
}

#[test]
#[should_panic(expected = "no recording starts")]
fn a_release_with_a_step_during_the_work_starts_once_it_is_done() {
    a_release_during_the_work_starts(false);
}

#[test]
fn a_release_with_a_step_during_the_work_starts_once_it_is_done_by_the_rules() {
    a_release_during_the_work_starts(true);
}

fn a_release_during_the_work_starts(rules: bool) {
    let_go_of_at_work(rules, |desk, _, name| starts_now(desk, name));
}

/// A key that starts at rest, pressed while the start waits, takes nothing from
/// the start; it doesn't reach the application in front, as today while a
/// press is remembered (`registered_today_tests.rs`).
#[test]
#[should_panic(expected = "no recording starts")]
fn another_key_after_such_a_release_changes_nothing() {
    another_key_after_it(false);
}

#[test]
fn another_key_after_such_a_release_changes_nothing_by_the_rules() {
    another_key_after_it(true);
}

fn another_key_after_it(rules: bool) {
    let_go_of_at_work(rules, |desk, known, name| {
        desk.tap(&known.key);
        starts_now(desk, name);
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
    });
}

/// Escape cancels only what shows a recording: here it is the
/// application's, and the start goes on waiting.
#[test]
#[should_panic(expected = "no recording starts")]
fn escape_after_such_a_release_changes_nothing() {
    escape_after_it(false);
}

#[test]
fn escape_after_such_a_release_changes_nothing_by_the_rules() {
    escape_after_it(true);
}

fn escape_after_it(rules: bool) {
    let_go_of_at_work(rules, |desk, _, name| {
        desk.escape();
        starts_now(desk, name);
        assert_eq!(desk.reached(), ["escape"], "{name}");
    });
}

/// The overlay's cross drops the start that waits, and the workflow is back
/// at rest, where the start key works.
#[test]
#[should_panic(expected = "no recording starts")]
fn a_cancel_after_such_a_release_drops_the_start_and_the_key_works() {
    a_cancel_after_it(false);
}

#[test]
fn a_cancel_after_such_a_release_drops_the_start_and_the_key_works_by_the_rules() {
    a_cancel_after_it(true);
}

fn a_cancel_after_it(rules: bool) {
    let_go_of_at_work(rules, |desk, known, name| {
        desk.command(Command::Cancel);
        assert_eq!(did(desk), ["cancel"], "{name}");
        desk.finish();
        assert!(!desk.records(), "{name}");
        desk.tap(&known.key);
        assert!(desk.records(), "{name}: {NOT_STARTED}");
    });
}

/// Another profile's keys apply meanwhile, of a workflow of its own.
#[test]
#[should_panic(expected = "no recording starts")]
fn a_change_of_the_profile_after_such_a_release_takes_no_start_away() {
    a_change_of_the_profile_after_it(false);
}

#[test]
fn a_change_of_the_profile_after_such_a_release_takes_no_start_away_by_the_rules() {
    a_change_of_the_profile_after_it(true);
}

fn a_change_of_the_profile_after_it(rules: bool) {
    let who = match rules {
        true => DecidedBy::Rules,
        false => DecidedBy::Coordinator,
    };
    let play = |platform, library, name: &str| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = starts_the_next(&known);
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&settings, WORK, own, platform);
        let desk = Desk::new(&settings, platform, library);
        let mut desk = match rules {
            true => desk.by_rules(),
            false => desk.by_the_older_way(),
        };
        desk.busy = true;
        desk.tap(&known.key);
        desk.press(ENDS);
        desk.release(ENDS);
        assert_eq!(did(&mut desk), [STARTS, "stop_recording"], "{name}");
        desk.profile(Some(WORK));
        starts_now(&mut desk, name);
    };
    everywhere(|platform, library, name| who.while_it_decides(|| play(platform, library, name)));
}
