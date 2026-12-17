//! The run: an event at a moment, in a circle with keys down, gives the
//! exits taken and where the run is then.

use super::super::run::{next_due, step, Event, Held, Position, Ran};
use super::super::*;
use super::{ending, exit};

/// ⌃Space as in the checks' base, a secret F1 that passes its key on, and
/// the command that toggles.
fn workflow() -> Workflow {
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit(
            "x1",
            0,
            On::Press,
            Some("ctrl+space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("x2", 1, On::Release, Some("ctrl+space"), 2, vec![]),
        Exit {
            ms: Some(500),
            ..exit("x3", 1, On::Time, Some("ctrl+space"), 3, vec![])
        },
        exit("x4", 2, On::Press, Some("ctrl+space"), 0, ending()),
        exit("x5", 3, On::Release, Some("ctrl+space"), 0, ending()),
        exit(
            "x6",
            0,
            On::Press,
            Some("f1"),
            4,
            vec![Step::of(Action::StartSecret)],
        ),
        exit(
            "x7",
            4,
            On::Press,
            Some(OTHER_KEY),
            0,
            vec![
                Step::of(Action::DiscardRecording),
                Step::with_key(Action::PassKey, "f1"),
                Step::with_key(Action::PassKey, OTHER_KEY),
            ],
        ),
        exit("x8", 4, On::Release, Some("f1"), 0, vec![]),
        exit(
            "x9",
            4,
            On::Time,
            Some("f1"),
            3,
            vec![Step::of(Action::RevealRecording)],
        ),
        exit(
            "x10",
            0,
            On::Command,
            Some(TOGGLE),
            2,
            vec![Step::of(Action::StartRecording)],
        ),
        exit("x11", 2, On::Command, Some(TOGGLE), 0, ending()),
    ];
    workflow
}

/// The ids of the exits taken, and the circle the run is in then.
fn taken(ran: &Ran) -> (Vec<String>, u32) {
    (
        ran.taken.iter().map(|exit| exit.id.clone()).collect(),
        ran.position.circle,
    )
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

/// `circle` with `keys` down since `since_ms`.
fn at(circle: u32, keys: &[&str], since_ms: u64) -> Position {
    Position {
        circle,
        held: keys.iter().map(|keys| Held::new(keys, since_ms)).collect(),
    }
}

#[test]
fn a_press_takes_its_exit_with_its_steps_and_holds_its_key() {
    let w = workflow();
    let ran = step(&w, &Position::rest(), Event::Press("ctrl+space"), 100);
    assert_eq!(taken(&ran), (ids(&["x1"]), 1));
    assert_eq!(ran.taken[0].steps, w.exits[0].steps);
    assert_eq!(ran.position, at(1, &["ctrl+space"], 100));
    let ran = step(&w, &at(2, &[], 0), Event::Press("CTRL+Space"), 100);
    assert_eq!(taken(&ran), (ids(&["x4"]), 0));
}

#[test]
fn the_hold_time_counts_from_the_press_and_passes_before_the_next_event() {
    let w = workflow();
    let held = at(1, &["ctrl+space"], 1000);
    assert_eq!(next_due(&w, &held), Some(1500), "the exit's own 500 ms");
    assert_eq!(next_due(&w, &at(2, &["ctrl+space"], 0)), None);
    // Not yet: nothing.
    let ran = step(&w, &held, Event::Tick, 1499);
    assert_eq!(taken(&ran), (vec![], 1));
    // At the very millisecond it passes.
    let ran = step(&w, &held, Event::Tick, 1500);
    assert_eq!(taken(&ran), (ids(&["x3"]), 3));
    assert!(ran.position.held[0].passed);
    // Second review 10: a release that comes after the hold time, before
    // anybody said the time passed, is a long one.
    let ran = step(&w, &held, Event::Release("ctrl+space"), 1700);
    assert_eq!(taken(&ran), (ids(&["x3", "x5"]), 0));
    let ran = step(&w, &held, Event::Release("ctrl+space"), 1200);
    assert_eq!(taken(&ran), (ids(&["x2"]), 2));
}

#[test]
fn two_hold_times_in_one_circle_pass_each_at_its_own_moment() {
    // Second review 10: the hold key and the instruction key both down,
    // each with its own time.
    let mut w = Workflow::new(300);
    w.exits = vec![
        exit("t1", 5, On::Time, Some("ctrl+space"), 6, vec![]),
        exit("t2", 5, On::Time, Some("tab"), 7, vec![]),
        exit("t3", 6, On::Time, Some("tab"), 8, vec![]),
        exit("t4", 7, On::Time, Some("ctrl+space"), 8, vec![]),
    ];
    let mut position = at(5, &["ctrl+space"], 0);
    position.held.push(Held::new("tab", 100));
    assert_eq!(next_due(&w, &position), Some(300));
    let ran = step(&w, &position, Event::Tick, 450);
    assert_eq!(taken(&ran), (ids(&["t1", "t3"]), 8));
    let ran = step(&w, &position, Event::Tick, 350);
    assert_eq!(taken(&ran), (ids(&["t1"]), 6));
    assert_eq!(next_due(&w, &ran.position), Some(400));
}

#[test]
fn a_release_goes_by_the_main_key() {
    let w = workflow();
    let ran = step(
        &w,
        &at(1, &["ctrl+space"], 0),
        Event::Release("ctrl+space"),
        100,
    );
    assert_eq!(taken(&ran), (ids(&["x2"]), 2));
    assert!(ran.position.held.is_empty());
    // Space up after ⌃ went up: the combination ends all the same (519 a).
    let ran = step(&w, &at(1, &["ctrl+space"], 0), Event::Release("space"), 100);
    assert_eq!(taken(&ran), (ids(&["x2"]), 2));
    // ⌃ alone going up ends nothing.
    let ran = step(&w, &at(1, &["ctrl+space"], 0), Event::Release("ctrl"), 100);
    assert_eq!(taken(&ran), (vec![], 1));
    assert_eq!(ran.position.held.len(), 1);
    // A key that isn't down.
    let ran = step(&w, &at(1, &[], 0), Event::Release("ctrl+space"), 100);
    assert_eq!(taken(&ran), (vec![], 1));
}

#[test]
fn a_press_of_a_key_that_is_down_is_the_system_s_repeat() {
    let w = workflow();
    let held = at(0, &["ctrl+space"], 0);
    let ran = step(&w, &held, Event::Press("ctrl+space"), 100);
    assert_eq!(ran.taken, Vec::<&Exit>::new());
    assert_eq!(ran.position, held);
}

#[test]
fn any_other_key_takes_the_exit_for_other_keys() {
    let w = workflow();
    let ran = step(&w, &at(4, &["f1"], 0), Event::Press("a"), 100);
    assert_eq!(taken(&ran), (ids(&["x7"]), 0));
    let ran = step(&w, &at(4, &["f1"], 0), Event::Release("f1"), 100);
    assert_eq!(taken(&ran), (ids(&["x8"]), 0));
}

#[test]
fn a_key_no_exit_names_does_nothing() {
    let w = workflow();
    let ran = step(&w, &at(2, &[], 0), Event::Press("f12"), 100);
    assert_eq!(taken(&ran), (vec![], 2));
    let ran = step(&w, &at(0, &["f12"], 0), Event::Release("f12"), 100);
    assert_eq!(taken(&ran), (vec![], 0));
    assert!(ran.position.held.is_empty());
}

#[test]
fn a_command_is_a_press_from_outside() {
    let w = workflow();
    let ran = step(&w, &Position::rest(), Event::Command(TOGGLE), 0);
    assert_eq!(taken(&ran), (ids(&["x10"]), 2));
    let ran = step(&w, &at(2, &[], 0), Event::Command(TOGGLE), 0);
    assert_eq!(taken(&ran), (ids(&["x11"]), 0));
    let ran = step(
        &w,
        &Position::rest(),
        Event::Command(TOGGLE_POST_PROCESS),
        0,
    );
    assert_eq!(taken(&ran), (vec![], 0));
}

#[test]
fn an_exit_with_a_step_this_version_doesn_t_know_isn_t_taken() {
    let mut w = workflow();
    w.exits[3]
        .steps
        .push(Step::of(Action::Unknown("speak_aloud".to_string())));
    let ran = step(&w, &at(2, &[], 0), Event::Press("ctrl+space"), 100);
    assert_eq!(ran.refused.map(|exit| exit.id.as_str()), Some("x4"));
    assert_eq!(taken(&ran), (vec![], 2));
}

#[test]
fn an_instruction_key_is_one_key_whatever_modifiers_of_a_held_key_come_with_it() {
    // Second review 1: ⇥ with ⌃ of the held ⌃Space down is ⇥.
    let mut w = workflow();
    w.exits.push(exit(
        "x12",
        3,
        On::Press,
        Some("tab"),
        5,
        vec![
            Step::of(Action::StopRecording),
            Step::of(Action::Recognize),
            Step::of(Action::StartInstruction),
        ],
    ));
    w.exits
        .push(exit("x13", 5, On::Release, Some("tab"), 0, ending()));
    let held = at(3, &["ctrl+space"], 0);
    let ran = step(&w, &held, Event::Press("ctrl+tab"), 900);
    assert_eq!(taken(&ran), (ids(&["x12"]), 5));
    let ran = step(&w, &ran.position, Event::Release("ctrl+tab"), 1000);
    assert_eq!(taken(&ran), (ids(&["x13"]), 0));
    // Modifiers no key that holds a recording has: no such key.
    let ran = step(&w, &held, Event::Press("alt+tab"), 900);
    assert_eq!(taken(&ran), (vec![], 3));
    // Not at rest, where nothing records.
    let ran = step(&w, &Position::rest(), Event::Press("ctrl+tab"), 900);
    assert_eq!(taken(&ran), (vec![], 0));
}
