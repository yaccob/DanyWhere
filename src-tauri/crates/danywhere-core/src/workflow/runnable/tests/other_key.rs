//! Another key at one box, and the button that gives it to every box still on
//! the old one: which boxes the hint names, which the button changes, and that
//! the same boxes run in the same places then.

use super::all_run::{facts, layer_named, systems};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::{default_values, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{loaded_for, KeyboardImplementation};
use crate::workflow::complete::as_it_runs;
use crate::workflow::edit::{change, Edit, News};
use crate::workflow::keys::same_key;
use crate::workflow::stored::{apply_template, runs as what_runs, settle};
use crate::workflow::templates::Template;
use std::collections::BTreeMap;

fn changed(workflow: &Workflow, edit: Edit) -> Workflow {
    let mut workflow = workflow.clone();
    let mut news = News {
        made: HashMap::new(),
        taken: &[],
    };
    assert!(change(&mut workflow, &edit, &mut news).is_ok());
    workflow
}

/// `workflow` with `keys` at the box `id` alone, and what is said of it then.
fn with_key(workflow: &Workflow, id: &str, keys: &str) -> (Workflow, Option<OtherKey>) {
    let edit = Edit::ChangeKey {
        exits: vec![id.to_string()],
        keys: keys.to_string(),
    };
    let workflow = changed(workflow, edit);
    let said = Runnable::of(&workflow).other_keys;
    let said = said.into_iter().find(|one| one.id == id);
    (workflow, said)
}

/// `workflow` once the button of `said` was pressed at a box on `keys`.
fn pressed(workflow: &Workflow, said: &OtherKey, keys: &str) -> Workflow {
    let edit = Edit::RenameKey {
        from: said.keys[0].clone(),
        to: keys.to_string(),
    };
    changed(workflow, edit)
}

/// The boxes that don't run and where, `new` taken for `old`.
fn stopped(workflow: &Workflow, old: &str, new: &str) -> BTreeSet<(String, u32, Vec<String>)> {
    let found = Runnable::of(workflow);
    let place = |one: &NotRunning| {
        let keys = |keys: &String| match same_key(keys, new) {
            true => old.to_string(),
            false => keys.clone(),
        };
        let mut down: Vec<String> = one.down.iter().map(keys).collect();
        down.sort();
        (one.id.clone(), one.state, down)
    };
    found.not_running().iter().map(place).collect()
}

/// Another key, f8, at the box `at`: what the hint names, whether before it,
/// and what the button changes, by the boxes' names. Those pressed, the same
/// boxes run in the same places as before.
fn says(boxes: &[Drawn], at: &str) -> (Vec<String>, bool, Vec<String>) {
    let was = flow(boxes);
    let old = was.exits.iter().find(|exit| exit.id == at).unwrap();
    let old = old.keys.clone().unwrap();
    let (workflow, said) = with_key(&was, at, "f8");
    let said = said.expect("a hint");
    if !said.all.is_empty() {
        let after = pressed(&workflow, &said, "f8");
        assert_eq!(stopped(&after, &old, "f8"), stopped(&was, &old, "f8"));
        let keys = |workflow: &Workflow| -> Vec<Option<String>> {
            let exits = workflow.exits.iter();
            exits.map(|exit| exit.keys.clone()).collect()
        };
        let (before, given) = (keys(&workflow), keys(&after));
        let given = (0..before.len()).filter(|at| before[*at] != given[*at]);
        let given: Vec<String> = given.map(|at| was.exits[at].id.clone()).collect();
        assert_eq!(given, said.all, "what it changes is what it says");
        assert_eq!(Runnable::of(&after).other_keys, []);
    }
    (said.next, said.before, said.all)
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// A key that is held: let go of before its hold time, held, and let go of
/// after it, with an instruction key pressed meanwhile.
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

#[test]
fn a_held_start_gives_its_new_key_to_every_box_on_the_old_one() {
    let waiting = names(&["1 release f5", "1 time f5"]);
    let all = ["1 release f5", "1 time f5", "3 release f5", "5 release f5"];
    let without_instruction = (waiting.clone(), false, names(&all[..3]));
    assert_eq!(says(&HELD[..6], "0 press f5"), without_instruction);
    assert_eq!(says(&HELD, "0 press f5"), (waiting, false, names(&all)));
}

#[test]
fn a_key_that_begins_and_ends_does_both_with_the_new_one() {
    let toggle = [
        (0, On::Press, "f5", 1, START),
        (1, On::Release, "f5", 2, NOTHING),
        (2, On::Press, "f5", 3, END),
        (3, On::Release, "f5", 0, NOTHING),
    ];
    let start = names(&["1 release f5", "2 press f5", "3 release f5"]);
    let said = (names(&["1 release f5"]), false, start);
    assert_eq!(says(&toggle, "0 press f5"), said);
    let end = names(&["0 press f5", "1 release f5", "3 release f5"]);
    let said = (names(&["3 release f5"]), false, end);
    assert_eq!(says(&toggle, "2 press f5"), said);
}

// Its release is that of other ends too: they get the key with it.
#[test]
fn an_end_gives_its_new_key_to_the_ends_that_share_its_release() {
    let shared = [
        DICTATION[0].clone(),
        (1, On::Press, "f6", 2, END),
        (1, On::Press, "f7", 3, NOTHING),
        (3, On::Release, "f7", 4, NOTHING),
        (4, On::Press, "f6", 2, END),
        DICTATION[2].clone(),
    ];
    let said = (
        names(&["2 release f6"]),
        false,
        names(&["1 press f6", "2 release f6"]),
    );
    assert_eq!(says(&shared, "4 press f6"), said);
}

// Backwards the same: the press before it left its own key down there.
#[test]
fn a_release_gives_its_new_key_to_what_stands_before_it() {
    let press = names(&["1 press f6"]);
    let said = (press.clone(), true, press);
    assert_eq!(says(&DICTATION, "2 release f6"), said);
    for (at, before) in [
        ("1 release f5", "0 press f5"),
        ("3 release f5", "1 time f5"),
    ] {
        let (next, is_before, all) = says(&HELD, at);
        assert_eq!((next, is_before), (names(&[before]), true), "{at}");
        assert_eq!(all.len(), 4, "{at}");
    }
}

// The compact picture gives it to the three as one; only the release after the
// hold time is left.
#[test]
fn a_key_given_to_a_whole_press_is_told_at_each_box_of_it() {
    let boxes = [
        (0, On::Press, "f5", 1, NOTHING),
        (1, On::Release, "f5", 2, START),
        (1, On::Time, "f5", 3, START),
        (2, On::Press, "f6", 4, END),
        (3, On::Release, "f5", 0, END),
        (4, On::Release, "f6", 0, NOTHING),
    ];
    assert_all_run(&boxes);
    let given = names(&["0 press f5", "1 release f5", "1 time f5"]);
    let edit = Edit::ChangeKey {
        exits: given.clone(),
        keys: "f8".to_string(),
    };
    let workflow = changed(&flow(&boxes), edit);
    let told = Runnable::of(&workflow).other_keys;
    let told_at = |id: &str| {
        let said = told.iter().filter(|one| one.id == id);
        let said = said.map(|one| (one.next.clone(), one.before, one.all.clone()));
        said.collect::<Vec<_>>()
    };
    let waiting = names(&["3 release f5"]);
    for id in &given {
        let said = (waiting.clone(), false, waiting.clone());
        assert_eq!(told_at(id), [said], "{id}");
    }
    assert_eq!(told_at(&waiting[0]), [(names(&["1 time f5"]), true, given)]);
    let after = pressed(&workflow, &told[0], "f8");
    assert_eq!(stopped(&after, "f5", "f8"), BTreeSet::new());
}

// Also where the press itself still runs by another way.
#[test]
fn a_box_that_runs_says_so_too() {
    let boxes = [
        DICTATION[0].clone(),
        (1, On::Press, "f6", 2, NOTHING),
        (2, On::Release, "f6", 3, NOTHING),
        (2, On::Press, "f9", 4, END),
        (3, On::Press, "f9", 4, END),
        (4, On::Release, "f9", 0, NOTHING),
    ];
    let (workflow, _) = with_key(&flow(&boxes), "1 press f6", "f8");
    let found = Runnable::of(&workflow);
    assert!(found.not_running().iter().all(|one| one.id != "1 press f6"));
    let said = (names(&["2 release f6"]), false, names(&["2 release f6"]));
    assert_eq!(says(&boxes, "1 press f6"), said);
}

// It would end up on one key with what has nothing to do with it.
#[test]
fn no_button_for_a_key_another_box_has_already() {
    let (_, said) = with_key(&flow(&HELD), "0 press f5", "f7");
    let said = said.expect("a hint");
    let waiting = names(&["1 release f5", "1 time f5"]);
    assert_eq!((said.next, said.all), (waiting, vec![]));
    assert_eq!(said.keys, ["f5"]);
}

// The program would refuse it: the new one would start twice at rest.
#[test]
fn no_button_where_a_state_would_have_the_key_twice() {
    let boxes = [
        (0, On::Press, "f5", 1, START),
        (0, On::Press, "f9", 1, START),
        (1, On::Release, "f5", 2, NOTHING),
        (2, On::Press, "f6", 3, END),
        (3, On::Release, "f6", 0, NOTHING),
    ];
    let said = Runnable::of(&flow(&boxes)).other_keys;
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].id, "0 press f9");
    assert_eq!(said[0].next, ["1 release f5"]);
    assert_eq!(said[0].all, Vec::<String>::new());
}

// What it lacks is its own release.
#[test]
fn no_hint_where_only_its_own_key_is_waited_for() {
    let boxes = [
        (0, On::Press, "f9", 1, START),
        (1, On::Time, "f9", 2, NOTHING),
        (2, On::Release, "f9", 0, END),
    ];
    let start = lacks("0 press f9", &[], release("f9", 1));
    assert!(not_running(&boxes).contains(&start));
    assert_eq!(Runnable::of(&flow(&boxes)).other_keys, []);
}

#[test]
fn no_button_where_two_keys_are_waited_for() {
    let mut boxes = HELD;
    boxes[2].2 = "f9";
    let (_, said) = with_key(&flow(&boxes), "0 press f5", "f8");
    let said = said.expect("a hint");
    assert_eq!(said.keys, ["f5", "f9"]);
    assert_eq!(said.all, Vec::<String>::new());
}

#[test]
fn boxes_drawn_as_one_count_as_one() {
    let twice = [
        DICTATION[0].clone(),
        (1, On::Press, "f7", 3, NOTHING),
        (3, On::Release, "f7", 1, NOTHING),
        (1, On::Press, "f6", 2, END),
        (3, On::Press, "f6", 4, END),
        (2, On::Release, "f6", 0, NOTHING),
        (4, On::Release, "f6", 0, NOTHING),
    ];
    let both = Edit::ChangeKey {
        exits: names(&["1 press f6", "3 press f6"]),
        keys: "f8".to_string(),
    };
    let found = Runnable::of(&changed(&flow(&twice), both)).other_keys;
    let given = names(&["2 release f6", "4 release f6"]);
    let of_presses = found.iter().filter(|one| !one.before);
    let all: Vec<&Vec<String>> = of_presses.map(|one| &one.all).collect();
    assert_eq!(all, [&given, &given]);
}

// ⌃Space and Space are two keys here, though one goes up for both; what
// doesn't run then says so.
#[test]
fn of_two_combinations_on_one_main_key_only_the_old_one_is_changed() {
    let boxes = [
        (0, On::Press, "ctrl+space", 1, START),
        (1, On::Release, "ctrl+space", 2, NOTHING),
        (2, On::Press, "space", 3, END),
        (3, On::Release, "space", 0, NOTHING),
    ];
    let release = names(&["1 release ctrl+space"]);
    let said = (release.clone(), false, release);
    assert_eq!(says(&boxes, "0 press ctrl+space"), said);

    let mixed = [
        (0, On::Press, "ctrl+space", 1, START),
        (1, On::Release, "ctrl+space", 2, NOTHING),
        (1, On::Time, "ctrl+space", 3, NOTHING),
        (2, On::Press, "f6", 4, END),
        (3, On::Release, "space", 0, END),
        (4, On::Release, "f6", 0, NOTHING),
    ];
    assert_all_run(&mixed);
    let (workflow, said) = with_key(&flow(&mixed), "0 press ctrl+space", "f8");
    let after = Runnable::of(&pressed(&workflow, &said.unwrap(), "f8"));
    let still: Vec<&str> = after.other_keys.iter().map(|one| one.id.as_str()).collect();
    let of_press = [
        "0 press ctrl+space",
        "1 release ctrl+space",
        "1 time ctrl+space",
    ];
    assert_eq!(still, [&of_press[..], &["3 release space"]].concat());
    let stops = after.not_running().iter().any(|one| one.id == still[3]);
    assert!(stops);
}

/// How often what came of another key at a box.
type Seen = BTreeMap<String, usize>;

/// Another key at each box of the workflow `values` make, one after the other,
/// and then the button: the same boxes run in the same places as before. A
/// command is no box: one that ends in a state waiting for another combination
/// on the same main key stops once that one is another key, and says so
/// (`complete/tests/by_command.rs`).
fn count(values: &ProfileValues, hold: u64, platform: KeyPlatform, seen: &mut Seen) {
    const NEW: &str = "ctrl+alt+shift+f12";
    let library = KeyboardImplementation::HandyKeys;
    let whole = as_it_runs(&what_runs(values, hold, platform, library).0.workflow);
    assert_eq!(Runnable::of(&whole).other_keys, [], "nothing was changed");
    let commands = whole.exits.iter().filter(|exit| exit.on == On::Command);
    let commands: BTreeSet<&String> = commands.map(|exit| &exit.id).collect();
    let stopped = |workflow: &Workflow, old: &str| {
        let mut all = stopped(workflow, old, NEW);
        all.retain(|(id, ..)| !commands.contains(id));
        all
    };
    for exit in &whole.exits {
        let Some(old) = named(exit) else { continue };
        let (workflow, said) = with_key(&whole, &exit.id, NEW);
        let before = stopped(&whole, old);
        let came = match said {
            None if stopped(&workflow, old) == before => "no hint, all as before",
            None => "NO HINT, others stop",
            Some(said) if said.keys.len() > 1 => "several keys, no button",
            Some(said) if said.all.is_empty() => "NO BUTTON for one key",
            Some(said) if !crate::key_sides::identical_press(&said.keys[0], old) => "ANOTHER KEY",
            Some(said) => match stopped(&pressed(&workflow, &said, NEW), old) == before {
                true => "button, all as before",
                false => "BUTTON, others stop",
            },
        };
        let what = format!("{}: {came}", exit.on.name());
        *seen.entry(what).or_default() += 1;
    }
}

#[test]
fn whichever_box_gets_another_key_the_button_makes_the_same_ones_run_again() {
    const PRESSED: &str = "press: button, all as before";
    let (mut factory, mut templates) = (Seen::new(), Seen::new());
    for platform in systems() {
        let settings = loaded_for(&facts(platform), serde_json::json!({}));
        let before = factory.get(PRESSED).copied();
        count(&default_values(&settings), 300, platform, &mut factory);
        let now = factory.get(PRESSED).copied();
        assert!(
            now > before,
            "no press with a button on {platform:?}: {factory:?}"
        );
        for template in Template::ALL {
            let mut settings = settings.clone();
            apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform).unwrap();
            settle(&mut settings, platform, None);
            let values = default_values(&settings);
            count(&values, 300, platform, &mut templates);
        }
    }
    println!("N3 the factory: {factory:#?}");
    println!("N3 the templates: {templates:#?}");
    let mut own = Seen::new();
    if let Some((values, hold)) = layer_named() {
        count(&values, hold, KeyPlatform::Macos, &mut own);
        println!("N3 the file's: {own:#?}");
    }
    // Every press says so. A release or a hold time doesn't everywhere: one of
    // the Linux factory's releases has no hint.
    let missed = |came: &&String| came.contains("NO HINT") && came.starts_with("press");
    assert_eq!(factory.keys().find(missed), None);
    let all = [factory, templates, own].map(|seen| seen.into_keys());
    for came in all.into_iter().flatten() {
        let is_wrong = came.contains("BUTTON") || came.contains("ANOTHER");
        assert!(!is_wrong, "{came}");
    }
}
