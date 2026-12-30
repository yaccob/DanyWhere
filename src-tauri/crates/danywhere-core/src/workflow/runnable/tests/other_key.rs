//! The boxes that wait for a press on another key than its own: which ones a box
//! that doesn't run names, whether a button may give them its key, and that the
//! way runs then.

use super::*;

/// What the box `name` says of the boxes on another key: those boxes, the key
/// for them, and the presses that need them.
type Says = (Vec<String>, Option<String>, Vec<String>);

fn says(boxes: &[Drawn], name: &str) -> Option<Says> {
    let workflow = flow(boxes);
    let found = Runnable::of(&workflow).with_other_keys(&workflow);
    let mut found = found.into_iter().filter(|one| one.id == name);
    let other = found.find_map(|one| one.other_key)?;
    Some((other.boxes, other.keys, other.needed_by))
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// `boxes`, those `at` on `keys`.
fn with_key<'a>(boxes: &[Drawn<'a>], at: &[&str], keys: &'a str) -> Vec<Drawn<'a>> {
    let mut boxes = boxes.to_vec();
    for one in &mut boxes {
        if at.contains(&name(one.0, &one.1, one.2).as_str()) {
            one.2 = keys;
        }
    }
    boxes
}

/// A key that is held: let go of before its hold time, held, and let go of
/// after it, with another key pressed meanwhile.
const HELD: [Drawn; 10] = [
    (0, On::Press, "f5", 1, START),
    (1, On::Release, "f5", 2, NOTHING),
    (1, On::Time, "f5", 3, NOTHING),
    (2, On::Press, "f6", 4, END),
    (3, On::Release, "f5", 0, END),
    (4, On::Release, "f6", 0, NOTHING),
    (3, On::Press, "f7", 5, NOTHING),
    (5, On::Release, "f7", 3, NOTHING),
    (5, On::Release, "f5", 6, END),
    (6, On::Release, "f7", 0, NOTHING),
];

// Every box that waits for the held key, those behind another key's press too:
// were one left out, the dictation wouldn't end from there.
#[test]
fn another_key_at_a_held_start_names_every_box_that_waits_for_the_old_one() {
    assert_all_run(&HELD);
    let changed = with_key(&HELD, &["0 press f5"], "f8");
    let waiting = ["1 release f5", "1 time f5", "3 release f5", "5 release f5"];
    let said = (names(&waiting), Some("f8".to_string()), vec![]);
    assert_eq!(says(&changed, "0 press f8"), Some(said));
    assert_all_run(&with_key(&changed, &waiting, "f8"));
}

#[test]
fn another_key_at_a_tapped_start_names_the_one_release_behind_it() {
    let tapped = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 2, NOTHING),
        (2, On::Press, "f6", 3, END),
        (3, On::Release, "f6", 0, NOTHING),
    ];
    assert_all_run(&tapped);
    let changed = with_key(&tapped, &["0 press f5"], "f8");
    let said = (names(&["1 release f5"]), Some("f8".to_string()), vec![]);
    assert_eq!(says(&changed, "0 press f8"), Some(said));
}

// Its button would take the release from the others that end by that key.
#[test]
fn a_release_another_press_needs_is_only_said_to_be_needed() {
    let shared = [
        DICTATION[0].clone(),
        (1, On::Press, "f6", 2, END),
        (1, On::Press, "f7", 3, NOTHING),
        (3, On::Release, "f7", 4, NOTHING),
        (4, On::Press, "f6", 2, END),
        DICTATION[2].clone(),
    ];
    assert_all_run(&shared);
    let changed = with_key(&shared, &["4 press f6"], "f8");
    let said = (vec![], None, names(&["1 press f6"]));
    assert_eq!(says(&changed, "4 press f8"), Some(said));

    // Nor may a release give its key to one of several presses before it.
    let changed = with_key(&shared, &["2 release f6"], "f8");
    let said = (vec![], None, names(&["1 press f6", "4 press f6"]));
    assert_eq!(says(&changed, "2 release f8"), Some(said));
}

// Whoever begins behind the press gets the same from there: the press, and what
// else is on its key.
#[test]
fn another_key_at_a_release_names_the_press_before_it_and_its_other_boxes() {
    let changed = with_key(&DICTATION, &["2 release f6"], "f8");
    let said = (names(&["1 press f6"]), Some("f8".to_string()), vec![]);
    assert_eq!(says(&changed, "2 release f8"), Some(said));

    let held = &HELD[..6];
    assert_all_run(held);
    let changed = with_key(held, &["1 release f5"], "f8");
    let others = ["0 press f5", "1 time f5", "3 release f5"];
    let said = (names(&others), Some("f8".to_string()), vec![]);
    assert_eq!(says(&changed, "1 release f8"), Some(said));
    assert_all_run(&with_key(&changed, &others, "f8"));
    // And the press offers the way back.
    let said = (names(&["1 release f8"]), Some("f5".to_string()), vec![]);
    assert_eq!(says(&changed, "0 press f5"), Some(said));
}

// Nothing says which of the two keys is meant.
#[test]
fn boxes_on_several_other_keys_are_named_without_a_key_for_them() {
    let changed = with_key(&HELD[..6], &["1 time f5", "3 release f5"], "f9");
    let changed = with_key(&changed, &["0 press f5"], "f8");
    let waiting = ["1 release f5", "1 time f9", "3 release f9"];
    let said = (names(&waiting), None, vec![]);
    assert_eq!(says(&changed, "0 press f8"), Some(said));
}

// The start key may still be down as an end is pressed; its release is the
// start's, and the end's release none of the start's, which waits for no key.
#[test]
fn each_press_names_only_what_waits_for_its_own_key() {
    let whole = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 2, NOTHING),
        (1, On::Press, "f6", 3, END),
        (2, On::Press, "f6", 6, END),
        (3, On::Release, "f5", 6, NOTHING),
        (3, On::Release, "f6", 4, NOTHING),
        (4, On::Release, "f5", 0, NOTHING),
        (6, On::Release, "f6", 0, NOTHING),
    ];
    assert_all_run(&whole);
    let changed = with_key(&whole, &["1 press f6"], "f8");
    let said = (names(&["3 release f6"]), Some("f8".to_string()), vec![]);
    assert_eq!(says(&changed, "1 press f8"), Some(said));

    let changed = with_key(&DICTATION, &["1 press f6"], "f8");
    let said = (names(&["2 release f6"]), Some("f8".to_string()), vec![]);
    assert_eq!(says(&changed, "1 press f8"), Some(said));
    assert_eq!(says(&changed, "0 press f5"), None);
    // Where none waits, one is missing, and nothing else is said.
    assert_eq!(says(&changed[..2], "1 press f8"), None);
}
