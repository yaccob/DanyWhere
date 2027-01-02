//! One transition on several keys, any one of which does it (`Exit::triggers`;
//! user, 2026-12-31: "wenn mehrere Tasten mit ‚oder‘ definiert werden können,
//! dann ist das ein Übergang und kann auch nur in einen Übergang führen"): from
//! the key as the system reports it to what follows the text, on every system
//! with every keyboard library.

use std::collections::BTreeSet;

use super::workflow_states::{
    doing, drawn_on_the_page, everywhere, exit, exits, factory, known, Desk, REST_, SWITCH, THREE,
    TWO,
};
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{on_system, testing::MemoryFile, AppSettings, KeyboardImplementation};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::runnable::{Lacks, NotRunning};
use crate::workflow::stored::LISTS;
use crate::workflow::view::{view_by, WorkflowView};
use crate::workflow::{Action, On, Step as WorkflowStep, Workflow, PRESSED_KEY};

/// The keys of the user's example.
const ENDS: [&str; 3] = ["return", "shift+return", "space"];
/// The state a key of a list is down in.
const DOWN: Target = Target::New(3);
const ENDING: [Action; 4] = [
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];

/// `edit`, a new transition, on any one of `keys`.
fn on_any(edit: Edit, keys: &[&str]) -> [Edit; 2] {
    let keys = keys.iter().map(|keys| keys.to_string()).collect();
    [edit, Edit::SetKeys { exit: None, keys }]
}

/// `edit` ends the recording with its text, and its key follows.
fn ending_with_its_key(edit: Edit) -> Edit {
    let mut edit = doing(edit, &ENDING);
    if let Edit::AddExit { steps, .. } = &mut edit {
        steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    }
    edit
}

/// ⌃F9 leads to a state and back, each time as it goes up.
fn switches() -> Vec<Edit> {
    let [on, off] = [10, 11].map(Target::New);
    vec![
        exit(REST_, On::Press, SWITCH, on),
        exit(on, On::Release, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, off),
        exit(off, On::Release, SWITCH, REST_),
    ]
}

/// F8 begins a dictation in the state [`switches`] leads to.
fn begins() -> Vec<Edit> {
    let down = Target::New(12);
    let start = exit(TWO, On::Press, "f8", down);
    let mut edits = switches();
    edits.extend([
        doing(start, &[Action::StartRecording]),
        exit(down, On::Release, "f8", THREE),
    ]);
    edits
}

/// The user's example: one transition for the press of any of `pressed`, one
/// state, one transition for the release of any of `released`, which ends the
/// recording and lets its key follow.
fn example(pressed: &[&str], released: &[&str]) -> Vec<Edit> {
    let mut edits = begins();
    edits.extend(on_any(exit(THREE, On::Press, pressed[0], DOWN), pressed));
    let up = exit(DOWN, On::Release, released[0], TWO);
    edits.extend(on_any(ending_with_its_key(up), released));
    edits
}

/// Runs `check` with a desk at rest and what the page shows, with `edits` drawn
/// beside the factory's workflow, on every system with every library.
fn desks(edits: impl Fn() -> Vec<Edit>, check: impl Fn(Desk, &WorkflowView, &str)) {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = drawn(edits(), platform, library);
        let view = view_by(&settings, &Scope::Defaults, platform, false, true);
        let desk = Desk::new(&settings, platform, library);
        check(desk, &view.expect("the defaults"), name);
    });
}

fn drawn(edits: Vec<Edit>, platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let factory = factory(platform, library);
    drawn_on_the_page(&factory, DEFAULT_PROFILE_ID, edits, platform)
}

/// The keys each dictation at `desk` ended by.
fn ended_with(desk: &Desk) -> Vec<String> {
    desk.shared.app().ended_with.clone()
}

/// One dictation begun by `start` and ended by a tap of `end`.
fn dictates(desk: &mut Desk, start: &str, end: &str, name: &str) {
    desk.tap(start);
    assert!(desk.records(), "{name}: {start} begins");
    desk.until(desk.now + 1_000);
    desk.press(end);
    desk.until(desk.now + 100);
    desk.release(end);
    desk.until(desk.now + 1_000);
    assert!(!desk.records(), "{name}: {end} ends");
    desk.finish();
    desk.until(desk.now + 3_000);
}

#[test]
fn any_of_three_keys_ends_the_recording_as_it_goes_up_and_follows_the_text() {
    desks(
        || example(&ENDS, &ENDS),
        |mut desk, view, name| {
            desk.tap(SWITCH);
            for end in ENDS {
                desk.tap("f8");
                desk.until(desk.now + 1_000);
                desk.press(end);
                desk.until(desk.now + 100);
                assert!(desk.records(), "{name}: goes on while {end} is down");
                desk.release(end);
                desk.until(desk.now + 1_000);
                assert!(!desk.records(), "{name}: {end} ends");
                desk.finish();
                desk.until(desk.now + 3_000);
            }
            assert_eq!(ended_with(&desk), ENDS, "{name}");
            assert_eq!(view.not_running, [], "{name}");
            assert_eq!(view.unregistered_keys, [], "{name}");
        },
    );
}

#[test]
fn any_of_three_keys_ends_the_recording_as_it_goes_down() {
    let edits = || {
        let mut edits = begins();
        let end = ending_with_its_key(exit(THREE, On::Press, ENDS[0], TWO));
        edits.extend(on_any(end, &ENDS));
        edits
    };
    desks(edits, |mut desk, _, name| {
        desk.tap(SWITCH);
        for end in ENDS {
            dictates(&mut desk, "f8", end, name);
        }
        assert_eq!(ended_with(&desk), ENDS, "{name}");
    });
}

/// At rest and in a state of its own; there the key that is down holds the
/// recording, and another one of the list does nothing meanwhile.
#[test]
fn a_recording_held_by_one_of_two_keys_ends_as_that_one_goes_up() {
    const HOLDS: [&str; 2] = ["ctrl+f7", "ctrl+f8"];
    for from in [REST_, TWO] {
        let edits = || {
            let mut edits = switches();
            let start = doing(
                exit(from, On::Press, HOLDS[0], THREE),
                &[Action::StartRecording],
            );
            edits.extend(on_any(start, &HOLDS));
            let up = exit(THREE, On::Release, HOLDS[0], from);
            edits.extend(on_any(ending_with_its_key(up), &HOLDS));
            edits
        };
        desks(edits, |mut desk, _, name| {
            if from == TWO {
                desk.tap(SWITCH);
            }
            for [own, other] in [HOLDS, [HOLDS[1], HOLDS[0]]] {
                desk.press(own);
                desk.until(desk.now + 1_000);
                assert!(desk.records(), "{name}, {from:?}: {own} begins");
                desk.press(other);
                desk.until(desk.now + 200);
                desk.release(other);
                desk.until(desk.now + 200);
                assert!(desk.records(), "{name}, {from:?}: {own} is still down");
                desk.release(own);
                desk.until(desk.now + 1_000);
                assert!(!desk.records(), "{name}, {from:?}: {own} went up");
                desk.finish();
                desk.until(desk.now + 3_000);
            }
            assert_eq!(ended_with(&desk), HOLDS, "{name}, {from:?}");
        });
    }
}

/// Two of the list down at once: the first one takes the transition, and its
/// release the next, whichever goes up first.
#[test]
fn of_two_keys_down_the_first_one_counts() {
    for first_up in [0, 1] {
        desks(
            || example(&ENDS, &ENDS),
            |mut desk, _, name| {
                let keys = ["return", "space"];
                desk.tap(SWITCH);
                desk.tap("f8");
                desk.until(desk.now + 1_000);
                desk.press(keys[0]);
                desk.press(keys[1]);
                desk.release(keys[first_up]);
                desk.until(desk.now + 500);
                assert_eq!(desk.records(), first_up == 1, "{name}: {first_up}");
                desk.release(keys[1 - first_up]);
                desk.until(desk.now + 500);
                assert!(!desk.records(), "{name}: {first_up}");
                assert_eq!(ended_with(&desk), ["return"], "{name}: {first_up}");
            },
        );
    }
}

/// A key that is down as one comes to the state takes nothing there, however
/// often the system repeats it, until it is pressed anew.
#[test]
fn a_key_of_the_list_that_is_down_already_does_nothing_until_pressed_anew() {
    let keys = ["f8", "f7"];
    let edits = || {
        let mut edits = switches();
        let start = exit(TWO, On::Press, "f8", THREE);
        edits.push(doing(start, &[Action::StartRecording]));
        edits.push(exit(THREE, On::Release, "f8", THREE));
        let end = ending_with_its_key(exit(THREE, On::Press, keys[0], TWO));
        edits.extend(on_any(end, &keys));
        edits
    };
    desks(edits, |mut desk, _, name| {
        desk.tap(SWITCH);
        desk.press("f8");
        for _ in 0..5 {
            desk.until(desk.now + 300);
            desk.comes_again("f8");
        }
        assert!(desk.records(), "{name}: still down");
        desk.release("f8");
        desk.until(desk.now + 500);
        assert!(desk.records(), "{name}: up");
        desk.tap("f8");
        assert!(!desk.records(), "{name}: pressed anew");
        assert_eq!(ended_with(&desk), ["f8"], "{name}");
    });
}

/// Any of [`ENDS`] ends the recording as it goes up, and its key follows; what
/// `held` does is done for the hold time of any of `time` before.
fn tapped_or(held: impl Fn(Edit) -> Edit, time: &[&str]) -> Vec<Edit> {
    let mut edits = example(&ENDS, &ENDS);
    let over = Target::New(4);
    edits.extend(on_any(held(exit(DOWN, On::Time, time[0], over)), time));
    edits.extend(on_any(exit(over, On::Release, ENDS[0], TWO), &ENDS));
    edits
}

#[test]
fn a_list_tapped_and_held_does_what_is_drawn_for_each() {
    let drops = |hold| doing(hold, &[Action::DiscardRecording]);
    desks(
        || tapped_or(drops, &ENDS),
        |mut desk, _, name| {
            desk.tap(SWITCH);
            for end in ENDS {
                desk.tap("f8");
                desk.until(desk.now + 1_000);
                desk.press(end);
                desk.until(desk.now + 1_000);
                assert!(!desk.records(), "{name}: {end} held");
                desk.release(end);
                desk.until(desk.now + 1_000);
                dictates(&mut desk, "f8", end, name);
            }
            assert_eq!(ended_with(&desk), ENDS, "{name}: only those tapped");
        },
    );
}

/// One hold time drawn for either combination of one key: the key follows as it
/// was pressed, not as the hold time is drawn.
#[test]
fn a_key_held_follows_the_text_as_it_was_pressed() {
    for drawn in ["return", "shift+return"] {
        desks(
            || tapped_or(ending_with_its_key, &[drawn]),
            |mut desk, _, name| {
                desk.tap(SWITCH);
                for end in ["return", "shift+return"] {
                    desk.tap("f8");
                    desk.until(desk.now + 1_000);
                    desk.press(end);
                    desk.until(desk.now + 1_000);
                    assert!(!desk.records(), "{name}, {drawn} drawn: {end} held");
                    desk.release(end);
                    desk.finish();
                    desk.until(desk.now + 3_000);
                }
                let ended = ended_with(&desk);
                assert_eq!(ended, ["return", "shift+return"], "{name}, {drawn} drawn");
            },
        );
    }
}

/// Of two hold times on one key the one of the combination that was pressed
/// counts.
#[test]
fn of_two_hold_times_on_one_key_the_one_that_was_pressed_counts() {
    let drops = |hold| doing(hold, &[Action::DiscardRecording]);
    let edits = || {
        let mut edits = tapped_or(drops, &["return"]);
        let over = Target::New(4);
        let time = exit(DOWN, On::Time, "shift+return", over);
        edits.push(ending_with_its_key(time));
        edits
    };
    desks(edits, |mut desk, _, name| {
        desk.tap(SWITCH);
        for end in ["return", "shift+return"] {
            desk.tap("f8");
            desk.until(desk.now + 1_000);
            desk.press(end);
            desk.until(desk.now + 1_000);
            assert!(!desk.records(), "{name}: {end} held");
            desk.release(end);
            desk.finish();
            desk.until(desk.now + 3_000);
        }
        assert_eq!(ended_with(&desk), ["shift+return"], "{name}");
    });
}

/// A key without a release where the others have theirs does nothing, and what
/// the page shows says so of that key alone.
#[test]
fn a_key_without_its_release_does_nothing_and_the_others_go() {
    desks(
        || example(&["return", "f7", "space"], &["return", "space"]),
        |mut desk, view, name| {
            desk.tap(SWITCH);
            desk.tap("f8");
            desk.until(desk.now + 1_000);
            desk.tap("f7");
            desk.until(desk.now + 1_000);
            assert!(desk.records(), "{name}: F7 does nothing");
            desk.tap("space");
            desk.until(desk.now + 1_000);
            assert!(!desk.records(), "{name}: Space ends");
            desk.finish();
            desk.until(desk.now + 3_000);
            dictates(&mut desk, "f8", "return", name);
            assert_eq!(ended_with(&desk), ["space", "return"], "{name}");
            let [lacks] = &view.not_running[..] else {
                panic!("{name}: {:?}", view.not_running);
            };
            assert_eq!(lacks.keys.as_deref(), Some("f7"), "{name}");
            let release = Lacks::Release {
                keys: vec!["f7".to_string()],
                state: state_of_the_keys(view),
            };
            assert_eq!(lacks.lacks, [release], "{name}");
        },
    );
}

/// ⇧↩ ends by a release that names ↩ alone, or ⌘↩, as it does by one that names
/// it, and follows the text as it was pressed.
#[test]
fn a_combination_ends_by_the_release_that_names_its_main_key() {
    for released in [&ENDS[..], &["return", "space"], &["space", "cmd+return"]] {
        desks(
            || example(&ENDS, released),
            |mut desk, view, name| {
                assert_eq!(view.not_running, [], "{name}, {released:?}");
                desk.tap(SWITCH);
                for end in ENDS {
                    dictates(&mut desk, "f8", end, name);
                }
                assert_eq!(ended_with(&desk), ENDS, "{name}, {released:?}");
            },
        );
    }
}

/// The state the press of a list leads to, in the picture `view` shows.
fn state_of_the_keys(view: &WorkflowView) -> u32 {
    let mut ways = view.diagram.transitions.iter();
    let press = ways.find(|way| !way.more.is_empty()).expect("the list");
    view.diagram.states[press.to.expect("a state") as usize].circle
}

/// What can't be sent can't follow the text: that key does nothing, and the
/// others go.
#[test]
fn a_key_that_cannot_be_sent_does_nothing_and_the_others_go() {
    let library = KeyboardImplementation::HandyKeys;
    let platform = KeyPlatform::current();
    let mut edits = begins();
    let keys = ["shift_right", "return", "space"];
    let end = ending_with_its_key(exit(THREE, On::Press, keys[0], TWO));
    edits.extend(on_any(end, &keys));
    let settings = drawn(edits, platform, library);
    let mut desk = Desk::new(&settings, platform, library);
    desk.tap(SWITCH);
    desk.tap("f8");
    desk.until(desk.now + 1_000);
    desk.tap("shift_right");
    desk.until(desk.now + 1_000);
    assert!(desk.records());
    desk.escape();
    desk.until(desk.now + 1_000);
    for end in ["return", "space"] {
        dictates(&mut desk, "f8", end, "beside a key that can't be sent");
    }
    assert_eq!(ended_with(&desk), ["return", "space"]);
    let view = view_by(&settings, &Scope::Defaults, platform, false, true).unwrap();
    let alone = view.not_running.iter().map(|one| one.keys.as_deref());
    assert_eq!(alone.collect::<Vec<_>>(), [Some("shift_right")]);
}

/// A key the keyboard library doesn't take, as a file from another computer may
/// have it.
#[test]
fn a_key_this_computer_does_not_take_does_nothing_and_the_others_go() {
    let library = KeyboardImplementation::Tauri;
    let platform = KeyPlatform::current();
    let keys = ["shift_right+f7", "return", "space"];
    let mut settings = drawn(
        example(&["f7", "return", "space"], &ENDS),
        platform,
        library,
    );
    let mut value = settings.default_values.clone().unwrap().workflow.unwrap();
    for exit in value["exits"].as_array_mut().unwrap() {
        if exit["keys"] == "f7" && exit.get("more_keys").is_some() {
            exit["keys"] = keys[0].into();
        }
    }
    settings.default_values.as_mut().unwrap().workflow = Some(value.clone());
    settings.workflow = Some(value);
    let mut desk = Desk::new(&settings, platform, library);
    assert!(!desk.keys().contains(&keys[0].to_string()));
    desk.tap(SWITCH);
    for end in ["return", "space"] {
        dictates(
            &mut desk,
            "f8",
            end,
            "beside a key this computer doesn't take",
        );
    }
    let view = view_by(&settings, &Scope::Defaults, platform, false, true).unwrap();
    let said = |one: &&NotRunning| {
        one.keys.as_deref() == Some(keys[0])
            && matches!(&one.lacks[..], [Lacks::Fault { code, .. }] if code == "key-not-taken")
    };
    assert_eq!(
        view.not_running.iter().filter(said).count(),
        1,
        "{:?}",
        view.not_running
    );
}

/// A key of the start and of the end at once, and the workflow comes back from
/// its file as it was.
#[test]
fn the_file_holds_one_transition_for_all_its_keys() {
    let platform = KeyPlatform::current();
    let settings = drawn(
        example(&ENDS, &ENDS),
        platform,
        KeyboardImplementation::HandyKeys,
    );
    let exits = exits(&settings, platform);
    let lists = exits.iter().filter(|exit| exit.has_several_keys());
    let ons: Vec<&On> = lists.clone().map(|exit| &exit.on).collect();
    assert_eq!(ons, [&On::Press, &On::Release]);
    for exit in lists {
        let keys: Vec<Option<&str>> = exit.triggers().map(|key| key.keys).collect();
        assert_eq!(keys, ENDS.map(Some));
        let file = serde_json::to_value(exit).unwrap();
        assert_eq!(file["keys"], "return");
        assert_eq!(file["more_keys"], serde_json::json!(ENDS[1..]));
    }
}

/// Where none of its keys works, the transition doesn't, and the page says so
/// once with what each of them lacks.
#[test]
fn a_transition_none_of_whose_keys_works_is_said_once() {
    desks(
        || example(&ENDS, &["f6", "f7"]),
        |_, view, name| {
            // The start too, whose recording nothing ends, each once and whole.
            let whole = view.not_running.iter().filter(|one| one.keys.is_none());
            let ids: BTreeSet<&str> = whole.map(|one| &*one.id).collect();
            assert_eq!((ids.len(), view.not_running.len()), (4, 4), "{name}");
            let state = state_of_the_keys(view);
            let release = |keys: &str| Lacks::Release {
                keys: vec![keys.to_string()],
                state,
            };
            let lacks = ENDS.map(release);
            let press = |one: &&NotRunning| one.lacks == lacks;
            assert_eq!(view.not_running.iter().filter(press).count(), 1, "{name}");
        },
    );
}

/// Any of `keys` begins a dictation in the state [`switches`] leads to, which
/// runs on `held` as long as the key is down, else until F9.
fn started_by(keys: &[&str], held: bool) -> Vec<Edit> {
    let start = exit(TWO, On::Press, keys[0], THREE);
    let mut edits = switches();
    edits.extend(on_any(doing(start, &[Action::StartRecording]), keys));
    edits.extend(match held {
        true => {
            let up = exit(THREE, On::Release, keys[0], TWO);
            on_any(ending_with_its_key(up), keys)
        }
        false => on_any(doing(exit(THREE, On::Press, "f9", TWO), &ENDING), &["f9"]),
    });
    edits
}

/// While the dictation before is worked on, the start waits. The key that holds
/// it goes on to hold it, whatever other key of the list goes down; where no
/// key does, another one takes it back as the same one would.
#[test]
fn another_key_of_the_list_takes_back_only_a_start_that_no_key_holds() {
    let keys = ["f7", "f8"];
    for held in [true, false] {
        desks(
            || started_by(&keys, held),
            |mut desk, _, name| {
                let what = format!("{name}, held: {held}");
                desk.tap(SWITCH);
                desk.busy = true;
                desk.press("f7");
                desk.until(desk.now + 1_000);
                desk.release("f7");
                if !held {
                    desk.tap("f9");
                }
                desk.until(desk.now + 500);
                assert!(!desk.records() && desk.is_at_work(), "{what}: at work");
                desk.press("f7");
                if !held {
                    desk.release("f7");
                }
                desk.until(desk.now + 500);
                desk.tap("f8");
                desk.until(desk.now + 500);
                desk.busy = false;
                desk.finish();
                assert_eq!(desk.records(), held, "{what}");
                if held {
                    desk.until(desk.now + 1_000);
                    desk.release("f7");
                    desk.until(desk.now + 500);
                    assert!(!desk.records(), "{what}: let go of");
                }
            },
        );
    }
}

/// Nor does a key hold it that was down before and would end the recording as it
/// goes up, but didn't ask for it.
#[test]
fn a_start_is_taken_back_while_a_key_that_did_not_ask_for_it_is_down() {
    let keys = ["f7", "f8"];
    let edits = || {
        let start = exit(TWO, On::Press, keys[0], THREE);
        let mut edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
        ];
        edits.extend(on_any(doing(start, &[Action::StartRecording]), &keys));
        edits.push(doing(exit(THREE, On::Release, SWITCH, REST_), &ENDING));
        edits
    };
    for taken_back in [false, true] {
        desks(edits, |mut desk, _, name| {
            desk.busy = true;
            desk.press(SWITCH);
            desk.tap("f7");
            desk.until(desk.now + 1_000);
            desk.release(SWITCH);
            desk.until(desk.now + 500);
            assert!(desk.is_at_work(), "{name}: at work");
            desk.press(SWITCH);
            desk.tap("f7");
            desk.until(desk.now + 500);
            if taken_back {
                desk.tap("f8");
                desk.until(desk.now + 500);
            }
            desk.busy = false;
            desk.finish();
            assert_eq!(desk.records(), !taken_back, "{name}: {taken_back}");
        });
    }
}

/// The start the lists have gets a second key on the page, with what its own
/// goes on to do. Either begins a dictation, and the lists, which know one key
/// for it, put another one in the place of theirs alone.
#[test]
fn a_start_of_the_lists_takes_a_second_key_and_keeps_it() {
    const SECOND: &str = "ctrl+f7";
    const NEW: &str = "ctrl+f6";
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let before = factory(platform, library);
        let own = known(&before, platform).key;
        let stored = before.default_values.as_ref().unwrap().workflow.clone();
        let stored = Workflow::from_json(&stored.unwrap()).unwrap().exits;
        let on_it = stored.into_iter();
        let on_it = on_it.filter(|exit| exit.keys.as_ref() == Some(&own));
        let edits = on_it.map(|exit| Edit::SetKeys {
            exit: Some(exit.id),
            keys: vec![own.clone(), SECOND.to_string()],
        });
        let settings = drawn_on_the_page(&before, DEFAULT_PROFILE_ID, edits.collect(), platform);
        let begins = |settings: &AppSettings, keys: [&str; 2]| {
            let mut desk = Desk::new(settings, platform, library);
            for keys in keys {
                desk.tap(keys);
                assert!(desk.records(), "{name}: {keys} begins");
                desk.until(desk.now + 1_000);
                desk.tap(keys);
                assert!(!desk.records(), "{name}: {keys} ends");
                desk.finish();
                desk.until(desk.now + 3_000);
            }
        };
        begins(&settings, [&own, SECOND]);

        let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
        let changed = on_system(platform, || {
            let changed = crate::settings::update(&memory, |settings| {
                // Every shortcut on that key, or they would no longer share one.
                let lists = serde_json::to_value(&*settings).unwrap();
                let changes = LISTS.map(|list| {
                    let mut entries = lists[list].clone();
                    for entry in entries.as_array_mut().unwrap() {
                        if entry["shortcut"] == own.as_str() {
                            entry["shortcut"] = NEW.into();
                        }
                    }
                    (list, entries)
                });
                crate::profile_layers::set_default_values(settings, &changes)
            });
            changed.expect("the lists take it");
            crate::settings::load(&memory)
        });
        begins(&changed, [NEW, SECOND]);
    });
}

/// What doesn't run stands at a place the picture shows, or it would show no
/// sign: where one of several keys alone has its release, and where two lists
/// lead into one state.
#[test]
fn what_does_not_run_stands_where_the_picture_shows_it() {
    // A hold time for a key that never comes there says something of the state.
    let nobody_holds = || exit(DOWN, On::Time, "f1", TWO);
    let one_release = || {
        let mut edits = example(&["return", "f5"], &["return"]);
        edits.push(nobody_holds());
        edits
    };
    let two_lists = || {
        let mut edits = example(&ENDS, &ENDS);
        let start = exit(TWO, On::Press, "f7", Target::New(5));
        edits.push(doing(start, &[Action::StartRecording]));
        edits.push(exit(Target::New(5), On::Release, "f7", Target::New(6)));
        let press = exit(Target::New(6), On::Press, "return", DOWN);
        edits.extend(on_any(press, &ENDS[..2]));
        edits.push(nobody_holds());
        edits
    };
    type Drawn<'a> = (&'a dyn Fn() -> Vec<Edit>, &'a [&'a [&'a str]]);
    let drawn: [Drawn; 2] = [
        (&one_release, &[&["return"]]),
        (&two_lists, &[&ENDS, &ENDS[..2]]),
    ];
    for (edits, one_of) in drawn {
        desks(edits, |_, view, name| {
            let state = state_of_the_keys(view);
            let mut states = view.diagram.states.iter();
            let shown = states.find(|shown| shown.circle == state).expect("a state");
            let lists = shown.one_of.iter();
            let lists = lists.map(|of| of.iter().map(|combo| &*combo.keys).collect::<Vec<_>>());
            assert_eq!(lists.collect::<Vec<_>>(), one_of, "{name}");
            let there = view.not_running.iter().filter(|one| one.state == state);
            let down: Vec<_> = there.map(|one| (&one.keys, &one.down)).collect();
            assert_eq!(down, [(&None, &shown.held)], "{name}");
        });
    }
}
