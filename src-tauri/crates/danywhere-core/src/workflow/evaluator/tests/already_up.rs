//! A state that only waits for keys to go up, come to with all of them up: the
//! wait is over (`over` in the rules). Two starts lead into one recording here,
//! and its end waits for the key of the first.

use super::super::super::checks::{check, Problem};
use super::super::super::run::{self, Event, Position};
use super::super::super::tests::on_macos;
use super::*;

const FIRST: &str = "f1";
const SECOND: &str = "f2";
const END: &str = "f3";

fn record() -> Vec<Step> {
    vec![Step::of(Action::StartRecording)]
}

/// `first` and `second` start into 1, `end` leads to 2, and from there on it is
/// as `waits` says: from, key, to.
fn two_starts(waits: &[(u32, &str, u32)]) -> Workflow {
    let mut exits = vec![
        exit("first", 0, On::Press, Some(FIRST), 1, record()),
        exit("second", 0, On::Press, Some(SECOND), 1, record()),
        exit("end", 1, On::Press, Some(END), 2, ending()),
    ];
    for (from, keys, to) in waits {
        let id = format!("{keys} up in {from}");
        exits.push(exit(&id, *from, On::Release, Some(keys), *to, vec![]));
    }
    workflow_of(exits)
}

/// A dictation begun with `start`, tapped, and ended.
fn dictated(run: &mut Run, start: &str) -> Vec<String> {
    let began = run.press(start);
    assert_eq!(acts(&began), ["start_recording"], "{start}");
    run.release(start);
    let ended = run.press(END);
    let ends: Vec<&str> = ended
        .acts
        .iter()
        .map(|act| act.step.action.name())
        .collect();
    assert!(ends.contains(&"insert"), "{ends:?}");
    ended.taken
}

/// Where the older run (`run.rs`) stands after `events`.
fn ran(workflow: &Workflow, events: &[Event]) -> Position {
    let mut position = Position::default();
    for (event, now_ms) in events.iter().zip(1_000..) {
        position = run::step(workflow, &position, *event, now_ms).position;
    }
    position
}

#[test]
fn a_dictation_by_another_start_comes_to_rest_and_the_next_one_begins() {
    let workflow = two_starts(&[(2, FIRST, 0)]);
    let mut run = Run::of(&workflow);
    for start in [SECOND, FIRST, SECOND] {
        assert_eq!(dictated(&mut run, start), ["end"], "{start}");
        assert_eq!(run.place.state, REST, "{start}");
        run.release(END);
        assert!(run.evaluator.is_rest(&run.place), "{start}");
    }
    let by_the_second = [
        Event::Press(SECOND),
        Event::Release(SECOND),
        Event::Press(END),
    ];
    assert_eq!(ran(&workflow, &by_the_second).circle, REST);
}

#[test]
fn with_its_key_still_down_the_state_waits() {
    let workflow = two_starts(&[(2, FIRST, 0)]);
    let mut run = Run::of(&workflow);
    run.press(FIRST);
    run.press(END);
    run.release(END);
    assert_eq!((run.place.state, run.down()), (2, vec![FIRST]));
    assert_eq!(run.release(FIRST).taken, ["f1 up in 2"]);
    assert!(run.evaluator.is_rest(&run.place));
    let held = [Event::Press(FIRST), Event::Press(END)];
    assert_eq!(ran(&workflow, &held).circle, 2);
}

/// Of a row of waits the ones over are passed, and the first whose key is down
/// lasts.
#[test]
fn a_row_of_waits_is_passed_up_to_the_key_that_is_down() {
    let workflow = two_starts(&[(2, FIRST, 3), (3, SECOND, 4), (4, END, 5), (5, FIRST, 0)]);
    let mut run = Run::of(&workflow);
    dictated(&mut run, SECOND);
    assert_eq!((run.place.state, run.down()), (4, vec![END]));
    run.release(END);
    assert!(run.evaluator.is_rest(&run.place));
    let mut run = Run::of(&workflow);
    run.press(SECOND);
    run.press(END);
    assert_eq!(run.place.state, 3, "the second is down");
}

/// The next start with the keys still down: they are let go of for it, and the
/// waits behind them are over.
#[test]
fn the_next_start_before_the_keys_are_up_begins() {
    let workflow = two_starts(&[(2, FIRST, 3), (3, "f8", 0)]);
    let mut run = Run::of(&workflow);
    run.press(FIRST);
    run.press(END);
    assert_eq!(run.place.state, 2);
    let next = run.press(SECOND);
    assert_eq!(acts(&next), ["start_recording"]);
    assert_eq!((next.place.state, next.to_app), (1, false));
    assert!(next.let_go.contains(&FIRST.to_string()), "{next:?}");
    // One wait is over already as the start comes, the next one by it.
    let workflow = two_starts(&[(2, FIRST, 3), (3, END, 4), (4, "f8", 0)]);
    for start in [FIRST, SECOND] {
        let mut run = Run::of(&workflow);
        dictated(&mut run, SECOND);
        assert_eq!((run.place.state, run.down()), (3, vec![END]));
        let next = run.press(start);
        assert_eq!(acts(&next), ["start_recording"], "{start}");
        assert_eq!((next.place.state, next.to_app), (1, false), "{start}");
        assert_eq!(next.let_go, [END], "{start}");
        run.release(start);
        assert_eq!(run.press(END).place.state, 3, "{start}");
        run.release(END);
        assert!(run.evaluator.is_rest(&run.place), "{start}");
    }
}

#[test]
fn a_command_from_outside_comes_to_rest() {
    let command = |id: &str, from, to, steps| {
        let name = Some(super::super::super::TOGGLE);
        exit(id, from, On::Command, name, to, steps)
    };
    let mut workflow = two_starts(&[(2, FIRST, 0)]);
    workflow.exits.push(command("on", 0, 1, record()));
    workflow.exits.push(command("off", 1, 2, ending()));
    let mut run = Run::of(&workflow);
    let toggle = || Happening::Command(super::super::super::TOGGLE.to_string());
    for _ in 0..2 {
        assert_eq!(run.does(toggle()).taken, ["on"]);
        assert_eq!(run.does(toggle()).taken, ["off"]);
        assert!(run.evaluator.is_rest(&run.place));
    }
}

/// The key counts as down until it is pressed again, and its release comes
/// first then.
#[test]
fn a_lost_release_is_waited_for_until_the_key_is_pressed_again() {
    let workflow = two_starts(&[(2, FIRST, 0)]);
    let mut run = Run::of(&workflow);
    run.press(FIRST);
    run.press(END);
    run.release(END);
    assert_eq!(run.place.state, 2);
    let again = run.does(Happening::PressAnew(FIRST.to_string()));
    assert_eq!(again.taken, ["f1 up in 2", "first"]);
    assert_eq!(run.place.state, 1);
}

/// Cancelled, a recording is back where it came from; where the key that went
/// up meanwhile leads that into a wait that is over, it is behind that.
#[test]
fn a_cancelled_recording_isnt_left_in_a_wait_that_is_over() {
    let mut workflow = two_starts(&[(2, FIRST, 0), (6, "f8", 0)]);
    workflow.exits.extend([
        exit("in", 0, On::Press, Some("f7"), 5, vec![]),
        exit("on", 5, On::Press, Some("f9"), 1, record()),
        exit("in up", 5, On::Release, Some("f7"), 6, vec![]),
    ]);
    let mut run = Run::of(&workflow);
    run.press("f7");
    run.press("f9");
    run.release("f7");
    let cancelled = run.does(Happening::Cancel);
    assert_eq!(acts(&cancelled), ["discard_recording"]);
    assert!(cancelled.taken.is_empty(), "nobody pressed a key");
    assert_eq!(run.place.state, REST);
}

/// F7 leads to 5, any other key from there to 6, which waits for `waits`.
fn left_by_any_other_key(waits: &str) -> Run {
    let mut workflow = two_starts(&[(6, waits, 0)]);
    workflow.exits.extend([
        exit("in", 0, On::Press, Some("f7"), 5, vec![]),
        exit("any", 5, On::Press, Some(OTHER_KEY), 6, vec![]),
    ]);
    let mut run = Run::of(&workflow);
    run.press("f7");
    run.release("f7");
    run
}

/// A key is down where it leads as any other one: that a state waits for it
/// isn't over as it is pressed, and the start it has at rest is none yet.
#[test]
fn a_key_that_leaves_as_any_other_is_down_where_a_state_waits_for_it() {
    let mut run = left_by_any_other_key(OTHER_KEY);
    let registered = run.evaluator.pressed_exit(&run.place, FIRST, |_| false);
    assert!(registered.is_none(), "{registered:?}");
    let left = run.press(FIRST);
    assert_eq!(left.taken, ["any"]);
    assert!(left.acts.is_empty(), "{left:?}");
    assert_eq!((run.place.state, run.down()), (6, vec![FIRST]));
    run.release(FIRST);
    assert!(run.evaluator.is_rest(&run.place));
    assert_eq!(acts(&run.press(FIRST)), ["start_recording"]);
}

/// Where the state waits for a key that is up, the run is at rest behind it,
/// and it is the next press that starts.
#[test]
fn a_key_that_leaves_as_any_other_starts_nothing_behind_a_wait() {
    let mut run = left_by_any_other_key("f8");
    let left = run.press(FIRST);
    assert_eq!(
        (left.taken, left.over),
        (vec!["any".to_string()], vec!["f8 up in 6".to_string()])
    );
    assert!(left.acts.is_empty());
    run.release(FIRST);
    assert!(run.evaluator.is_rest(&run.place));
    assert_eq!(acts(&run.press(FIRST)), ["start_recording"]);
}

/// A recording can wait as well: nothing but a cancel led out of there.
#[test]
fn a_recording_isnt_left_without_its_end() {
    let mut workflow = two_starts(&[(2, FIRST, 0), (7, FIRST, 1)]);
    workflow.exits[1].to = 7;
    let mut run = Run::of(&workflow);
    assert_eq!(dictated(&mut run, SECOND), ["end"]);
    assert_eq!(run.place.state, REST);
}

/// A state a person rests in stays: one with a box of its own for a press, a
/// hold time, a command or a cancel beside the release.
#[test]
fn a_state_with_another_box_stays() {
    let others = [
        exit("on", 2, On::Press, Some("f9"), 1, record()),
        exit("other", 2, On::Press, Some(OTHER_KEY), 2, vec![]),
        exit("held", 2, On::Time, Some("f9"), 1, record()),
        exit("command", 2, On::Command, Some("toggle"), 1, record()),
        exit(
            "cancel",
            2,
            On::Unknown("cancel".to_string()),
            None,
            0,
            vec![],
        ),
    ];
    for other in others {
        let mut workflow = two_starts(&[(2, FIRST, 0)]);
        let name = other.id.clone();
        workflow.exits.push(other);
        let mut run = Run::of(&workflow);
        dictated(&mut run, SECOND);
        assert_eq!(run.place.state, 2, "{name}");
        run.release(END);
        assert_eq!(run.place.state, 2, "{name}");
    }
}

#[test]
fn a_wait_for_two_keys_lasts_while_one_of_them_is_down() {
    let workflow = two_starts(&[(2, FIRST, 3), (2, END, 4), (3, END, 0), (4, FIRST, 0)]);
    let mut run = Run::of(&workflow);
    dictated(&mut run, SECOND);
    assert_eq!((run.place.state, run.down()), (2, vec![END]));
    run.release(END);
    assert!(run.evaluator.is_rest(&run.place));
}

/// What a release does, only the release itself does.
#[test]
fn a_release_with_actions_never_runs_by_itself() {
    let mut workflow = two_starts(&[(2, FIRST, 0)]);
    let release = workflow.exits.last_mut().unwrap();
    release.steps = record();
    release.to = 1;
    let mut run = Run::of(&workflow);
    dictated(&mut run, SECOND);
    assert_eq!(run.place.state, 2);
    // Nor behind a wait that is over.
    let mut workflow = two_starts(&[(2, FIRST, 3), (3, SECOND, 1)]);
    workflow.exits.last_mut().unwrap().steps = record();
    let mut run = Run::of(&workflow);
    dictated(&mut run, SECOND);
    assert_eq!(run.place.state, 3);
}

/// Of several waits that are over the first of the file leads on.
#[test]
fn of_several_waits_that_are_over_the_first_of_the_file_leads_on() {
    for (first, second, to) in [(FIRST, "f8", 5), ("f8", FIRST, 6)] {
        let to_of = |keys: &str| if keys == FIRST { 5 } else { 6 };
        let mut workflow = two_starts(&[(2, first, to_of(first)), (2, second, to_of(second))]);
        workflow.exits.extend([
            exit("a", 5, On::Press, Some("f9"), 1, record()),
            exit("b", 6, On::Press, Some("f9"), 1, record()),
        ]);
        let mut run = Run::of(&workflow);
        dictated(&mut run, SECOND);
        assert_eq!(run.place.state, to, "{first} first");
    }
}

/// Waits that lead to one another are left by the first that leads out of the
/// circle; where none does, the run stays where the box led.
#[test]
fn waits_in_a_circle_end() {
    let workflow = two_starts(&[(2, FIRST, 3), (3, SECOND, 2)]);
    let mut run = Run::of(&workflow);
    dictated(&mut run, SECOND);
    assert_eq!(run.place.state, 2);
    let itself = two_starts(&[(2, FIRST, 2)]);
    let mut run = Run::of(&itself);
    dictated(&mut run, SECOND);
    assert_eq!(run.place.state, 2);
    let workflow = two_starts(&[(2, FIRST, 3), (3, SECOND, 2), (3, "f8", 0)]);
    let mut run = Run::of(&workflow);
    dictated(&mut run, SECOND);
    assert_eq!(run.place.state, REST);
}

/// The checks go by the same rule: with either start every dictation comes to
/// rest, also where the first one is gone; a state with another box is still
/// found.
#[test]
fn the_checks_find_a_way_to_rest_where_the_run_has_one() {
    let found = |workflow: &Workflow| -> Vec<String> {
        let problems = check(workflow, &on_macos());
        let of_the_waits = problems.iter().filter(|problem| {
            matches!(
                problem,
                Problem::NoWayToRest { .. }
                    | Problem::ReleaseWithoutPress { .. }
                    | Problem::Unreachable { .. }
            )
        });
        of_the_waits.map(|problem| format!("{problem:?}")).collect()
    };
    let none: [String; 0] = [];
    let mut workflow = two_starts(&[(2, FIRST, 3), (3, "f8", 0)]);
    assert_eq!(found(&workflow), none);
    workflow.exits.remove(0);
    assert_eq!(found(&workflow), none);
    let other = exit("other", 2, On::Press, Some("f9"), 2, vec![]);
    workflow.exits.push(other);
    assert_ne!(found(&workflow), none);
}
