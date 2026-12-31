//! A key held for its recording is let go of at the end: where that can only
//! drop what was recorded, the recording doesn't begin, whatever other key could
//! have ended it.

use super::*;

/// F5 records while it is held, a short press drops what it recorded, and F6 ends
/// it too; then both are down.
const HELD: [Drawn; 10] = [
    (0, On::Press, "f5", 1, START),
    (1, On::Release, "f5", 0, DISCARD),
    (1, On::Time, "f5", 3, NOTHING),
    (3, On::Release, "f5", 0, END),
    (1, On::Press, "f6", 2, END),
    (3, On::Press, "f6", 2, END),
    (2, On::Release, "f5", 4, NOTHING),
    (2, On::Release, "f6", 5, NOTHING),
    (4, On::Release, "f6", 0, NOTHING),
    (5, On::Release, "f5", 0, NOTHING),
];

/// [`HELD`] without the box of that name.
fn without(gone: &str) -> Vec<Drawn<'static>> {
    let mut boxes = HELD.to_vec();
    boxes.retain(|(from, on, keys, ..)| name(*from, on, keys) != gone);
    assert_eq!(boxes.len(), HELD.len() - 1, "{gone}");
    boxes
}

/// What the box `id` lacks where it doesn't run, in the one place it is in.
fn lacked(found: &Runnable, id: &str) -> Vec<Lacks> {
    let mut told = found.not_running().iter().filter(|one| one.id == id);
    let first = told.next().map(|one| one.lacks.clone());
    assert_eq!(told.count(), 0, "{id}: in one place");
    first.unwrap_or_default()
}

#[test]
fn a_short_press_drops_what_a_long_one_ends() {
    assert_all_run(&HELD);
}

// The smallest case: F6 could end it, but the hand lets go of F5.
#[test]
fn a_held_key_whose_release_is_gone_begins_nothing_beside_another_end() {
    let boxes = without("3 release f5");
    assert!(!runs_at(&boxes, "0 press f5", &[]));
    let found = Runnable::of(&flow(&boxes));
    for id in ["0 press f5", "1 time f5"] {
        assert_eq!(lacked(&found, id), [release("f5", 3)], "{id}");
    }
}

// Drawn or not, a release that doesn't run is none, whatever is wrong with it;
// what is missing is said of it.
#[test]
fn a_held_key_whose_release_doesnt_run_begins_nothing_beside_another_end() {
    let end = "3 release f5";
    let exit = end.to_string();
    let wrong = [
        Lacks::NotCarriedOut { exit: exit.clone() },
        Lacks::Fault {
            exit,
            code: "post-process-never".to_string(),
        },
    ];
    for lacks in wrong {
        let stopped = Stopped::from([(end.to_string(), lacks.clone())]);
        let found = Runnable::but(&flow(&HELD), &stopped);
        for id in ["0 press f5", "1 time f5", end] {
            assert_eq!(lacked(&found, id), std::slice::from_ref(&lacks), "{id}");
        }
    }
    // What its steps lack stops it as well.
    let mut boxes = without(end);
    boxes.push((3, On::Release, "f5", 0, &[Action::StopRecording]));
    let found = Runnable::of(&flow(&boxes));
    let (action, need) = (Action::StopRecording, Need::Recognize);
    let lacks = step(action, need, end, Recorded::Shown);
    assert_eq!(lacked(&found, "0 press f5"), [lacks]);
}
