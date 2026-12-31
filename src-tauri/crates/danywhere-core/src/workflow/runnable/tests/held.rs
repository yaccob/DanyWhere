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
        let found = Runnable::but(&flow(&HELD), &stopped, &|_| true);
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

fn only_drops(id: &str) -> Lacks {
    let exit = id.to_string();
    Lacks::OnlyDrops { exit }
}

// Without its hold time, or with one that leads nowhere, letting go of the key
// drops whatever was said.
#[test]
fn a_held_key_that_only_drops_what_it_recorded_begins_nothing() {
    let time = "1 time f5";
    let boxes = without(time);
    let drops = only_drops("1 release f5");
    let twice = [&boxes[..], &[(1, On::Time, "f5", 0, DISCARD)]].concat();
    for boxes in [boxes, twice] {
        let found = Runnable::of(&flow(&boxes));
        assert_eq!(lacked(&found, "0 press f5"), std::slice::from_ref(&drops));
    }
    // The hold time is drawn, and is what doesn't run.
    let lacks = Lacks::NotCarriedOut {
        exit: time.to_string(),
    };
    let stopped = Stopped::from([(time.to_string(), lacks.clone())]);
    let found = Runnable::but(&flow(&HELD), &stopped, &|_| true);
    assert_eq!(lacked(&found, "0 press f5"), [lacks]);
    // Held long enough it is dropped too.
    let mut boxes = without("3 release f5");
    boxes.push((3, On::Release, "f5", 0, DISCARD));
    let found = Runnable::of(&flow(&boxes));
    for id in ["0 press f5", time] {
        assert_eq!(lacked(&found, id), [only_drops("3 release f5")], "{id}");
    }
}

// A key pressed to drop the recording is drawn for that: another one, and the
// one that began it once more.
#[test]
fn a_key_pressed_to_drop_the_recording_drops_it_going_up() {
    for key in ["f7", "f5"] {
        let tap = [
            (1, On::Press, key, 5, NOTHING),
            (5, On::Release, key, 0, DISCARD),
            (5, On::Press, "f8", 1, NOTHING),
        ];
        assert_all_run(&[&DICTATION[..], &tap].concat());
    }
}

// Which key began the recording, the place says: F8 leads to where F5 drops it.
#[test]
fn a_box_is_asked_for_by_the_key_that_began_the_recording() {
    let boxes = [
        (0, On::Press, "f5", 3, START),
        (0, On::Press, "f7", 1, START),
        (1, On::Press, "f5", 3, NOTHING),
        (3, On::Release, "f5", 1, NOTHING),
        (3, On::Press, "f8", 4, NOTHING),
        (4, On::Release, "f5", 0, DISCARD),
        (4, On::Press, "f6", 2, END),
        (1, On::Press, "f6", 2, END),
        (2, On::Release, "f6", 0, NOTHING),
    ];
    let workflow = flow(&boxes);
    let found = Runnable::of(&workflow);
    let mut exits = workflow.exits.iter();
    let exit = exits.find(|exit| exit.id == "3 press f8").unwrap();
    for began in [false, true] {
        let down = KeyDown {
            keys: "f5".to_string(),
            reported: "f5".to_string(),
            since_ms: 0,
            held: false,
            other: false,
            held_back: false,
            began,
            shows: false,
        };
        let place = Place {
            state: 3,
            recording: Recording::Text,
            down: vec![down],
            ..Place::rest()
        };
        assert_eq!(found.runs(&place, exit), !began, "began: {began}");
    }
}

// Nobody sees what a press records secretly, so its key may drop it however long
// it was held; where no press can, it shows, and then it begins nothing.
#[test]
fn a_secret_recording_may_only_be_dropped_where_it_can_be_secret() {
    let ends = &[
        Action::RevealRecording,
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ];
    let boxes = [
        &[
            (0, On::Press, "f5", 1, &[Action::StartSecret][..]),
            (1, On::Release, "f5", 0, DISCARD),
            (1, On::Press, "f6", 2, &ends[..]),
        ][..],
        &HELD[6..],
    ]
    .concat();
    let runs = |hides: &dyn Fn(&str) -> bool| {
        let found = Runnable::but(&flow(&boxes), &Stopped::new(), hides);
        lacked(&found, "0 press f5")
    };
    assert_eq!(runs(&|keys| keys == "f5"), []);
    assert_eq!(runs(&|keys| keys != "f5"), [only_drops("1 release f5")]);
}
