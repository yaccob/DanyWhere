//! A key held for its recording may drop it going up, as long as another way
//! brings the text, and the page is told; a release that doesn't run is none.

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

/// `boxes` without those of these names.
fn without<'a>(boxes: &[Drawn<'a>], gone: &[&str]) -> Vec<Drawn<'a>> {
    let mut left = boxes.to_vec();
    left.retain(|(from, on, keys, ..)| !gone.contains(&name(*from, on, keys).as_str()));
    assert_eq!(left.len(), boxes.len() - gone.len(), "{gone:?}");
    left
}

/// What the box `id` lacks where it doesn't run, in the one place it is in.
fn lacked(found: &Runnable, id: &str) -> Vec<Lacks> {
    let mut told = found.not_running().iter().filter(|one| one.id == id);
    let first = told.next().map(|one| one.lacks.clone());
    assert_eq!(told.count(), 0, "{id}: in one place");
    first.unwrap_or_default()
}

/// Every box of `boxes` runs, and those named `drops` drop what their key
/// recorded, however long it was held.
fn assert_all_run_and_drop(boxes: &[Drawn], drops: &[&str]) {
    assert_all_run(boxes);
    assert_eq!(Runnable::of(&flow(boxes)).only_drops, drops);
}

#[test]
fn a_short_press_drops_what_a_long_one_ends() {
    assert_all_run_and_drop(&HELD, &[]);
}

// Held to speak, F6 brings the text, and letting go of F5 drops it: with no hold
// time drawn, with one that drops it too, and where the recording is secret.
#[test]
fn a_held_key_that_drops_going_up_records_where_another_key_ends() {
    let boxes = without(&HELD, &["1 time f5", "3 release f5", "3 press f6"]);
    assert_all_run_and_drop(&boxes, &["1 release f5"]);
    let reveals = [&[Action::RevealRecording][..], END].concat();
    let mut secret = boxes.clone();
    secret[0].4 = &[Action::StartSecret];
    secret[2].4 = &reveals;
    assert_all_run_and_drop(&secret, &["1 release f5"]);
    let mut boxes = without(&HELD, &["3 release f5"]);
    boxes.push((3, On::Release, "f5", 0, DISCARD));
    assert_all_run_and_drop(&boxes, &["3 release f5"]);
}

// F8 leads to where letting go of F5 drops nothing more, and F6 ends it there.
#[test]
fn a_held_key_that_drops_going_up_records_where_another_key_leads_on_to_an_end() {
    let boxes = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 0, DISCARD),
        (1, On::Press, "f8", 2, NOTHING),
        (2, On::Release, "f8", 3, NOTHING),
        (2, On::Release, "f5", 4, NOTHING),
        (3, On::Release, "f5", 5, NOTHING),
        (4, On::Release, "f8", 5, NOTHING),
        (5, On::Press, "f6", 6, END),
        (6, On::Release, "f6", 0, NOTHING),
    ];
    assert_all_run_and_drop(&boxes, &["1 release f5"]);
}

// Every way drops it: that is none to its text.
#[test]
fn a_held_key_that_no_way_brings_the_text_of_begins_nothing() {
    let short = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 0, DISCARD),
    ];
    let long = [
        (1, On::Time, "f5", 3, NOTHING),
        (3, On::Release, "f5", 0, DISCARD),
    ];
    for (boxes, state) in [(short.to_vec(), 1), ([short, long].concat(), 3)] {
        assert!(!runs_at(&boxes, "0 press f5", &[]));
        let found = Runnable::of(&flow(&boxes));
        assert_eq!(lacked(&found, "0 press f5"), [no_end(state, &[])]);
        assert!(found.only_drops.is_empty(), "nothing begins");
    }
}

/// Letting go of F5 has dropped it by then: no way leads to its text, and the
/// press lacks `lacks`.
fn assert_begins_nothing(boxes: &[Drawn], lacks: Lacks) {
    assert!(!runs_at(boxes, "0 press f5", &[]), "the press runs");
    let found = Runnable::of(&flow(boxes));
    assert_eq!(lacked(&found, "0 press f5"), [lacks]);
    assert!(found.only_drops.is_empty(), "nothing begins");
}

// Half drawn: F6 ends it, but F5 is still down then, and its release leads to a
// state nothing leads out of. With F5 up F6 would do.
#[test]
fn an_end_that_runs_only_once_the_release_has_dropped_it_is_no_way() {
    let boxes = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 0, DISCARD),
        (1, On::Press, "f6", 2, END),
        (2, On::Release, "f6", 0, NOTHING),
        (2, On::Release, "f5", 4, NOTHING),
    ];
    assert_begins_nothing(&boxes, down_at_rest("f5", "2 release f6"));
}

// F5 can go down once more only after it went up.
#[test]
fn an_end_on_the_key_whose_release_drops_the_recording_is_no_way() {
    let drops = [(1, On::Release, "f5", 0, DISCARD)];
    assert_begins_nothing(&[&AGAIN[..], &drops].concat(), no_end(1, &[]));
}

/// F5 begins a recording, and pressed once more it ends it.
const AGAIN: [Drawn; 3] = [
    (0, On::Press, "f5", 1, START),
    (1, On::Press, "f5", 2, END),
    (2, On::Release, "f5", 0, NOTHING),
];

// The release would drop it, but where it leads nothing goes on: it doesn't run,
// F5 goes up, and pressed once more it brings the text, as if no release were
// drawn. That nothing goes on there may show late: F7 leads on from there, and
// only its own release is missing.
#[test]
fn a_dropping_release_that_turns_out_not_to_run_stops_no_start() {
    let late = [
        (3, On::Press, "f7", 4, NOTHING),
        (4, On::Time, "f7", 5, NOTHING),
        (5, On::Release, "f7", 0, NOTHING),
    ];
    assert_all_run_and_drop(&AGAIN, &[]);
    for beyond in [&[][..], &late] {
        let drops = [(1, On::Release, "f5", 3, DISCARD)];
        let boxes = [&AGAIN[..], &drops, beyond].concat();
        assert!(!runs_at(&boxes, "1 release f5", &[("f5", false)]));
        assert!(runs_at(&boxes, "0 press f5", &[]), "{}", beyond.len());
        assert!(runs_at(&boxes, "1 press f5", &[]), "{}", beyond.len());
    }
}

// Drawn or not, a release that doesn't run is none, whatever is wrong with it:
// the hold time that leads to it doesn't run, and the press does as long as F6
// ends what it records. What is missing is said of the release.
#[test]
fn a_release_that_doesnt_run_counts_as_one_that_isnt_there() {
    let end = "3 release f5";
    let exit = end.to_string();
    let not_carried_out = Lacks::NotCarriedOut { exit: exit.clone() };
    let fault = Lacks::Fault {
        exit,
        code: "post-process-never".to_string(),
    };
    let (action, need) = (Action::StopRecording, Need::Recognize);
    let unfinished = step(action, need, end, Recorded::Shown);
    for others in [&[][..], &["1 press f6", "3 press f6"]] {
        let whole = without(&HELD, others);
        let gone = without(&whole, &[end]);
        let mut half = gone.clone();
        half.push((3, On::Release, "f5", 0, &[Action::StopRecording]));
        let missing = match others {
            [] => release("f5", 3),
            _ => no_end(3, &["f5"]),
        };
        for (boxes, lacks, is_stopped) in [
            (&gone, missing, false),
            (&half, unfinished.clone(), false),
            (&whole, not_carried_out.clone(), true),
            (&whole, fault.clone(), true),
        ] {
            let stopped = is_stopped.then(|| (end.to_string(), lacks.clone()));
            let stopped: Stopped = stopped.into_iter().collect();
            let found = Runnable::but(&flow(boxes), &stopped, None);
            // What the press lacks where nothing else ends is the same.
            let of_press = [lacks.clone()];
            let of_press = &of_press[..usize::from(!others.is_empty())];
            assert_eq!(lacked(&found, "0 press f5"), of_press, "{others:?}");
            assert_eq!(lacked(&found, "1 time f5"), [lacks], "{others:?}");
            let drops = &["1 release f5"][..usize::from(others.is_empty())];
            assert_eq!(found.only_drops, drops, "{others:?}");
        }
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
        assert_all_run_and_drop(&[&DICTATION[..], &tap].concat(), &[]);
    }
}

/// F6 and ⇧F6 lead to one state, which has a release for each: what the one
/// lacks further on is nothing to the other, whichever is drawn first.
#[test]
fn of_two_releases_of_one_key_the_one_of_the_combination_pressed_counts() {
    let mut releases = [
        (2, On::Release, "f6", 3, NOTHING),
        (2, On::Release, "shift+f6", 0, END),
    ];
    for _ in 0..2 {
        let boxes = [
            &[
                (0, On::Press, "f5", 1, START),
                (1, On::Press, "f6", 2, NOTHING),
                (1, On::Press, "shift+f6", 2, NOTHING),
            ][..],
            &releases,
        ]
        .concat();
        assert!(runs_at(&boxes, "1 press shift+f6", &[]), "{releases:?}");
        let shift = [("shift+f6", false)];
        assert!(runs_at(&boxes, "2 release shift+f6", &shift));
        assert!(!runs_at(&boxes, "1 press f6", &[]), "{releases:?}");
        releases.reverse();
    }
}
