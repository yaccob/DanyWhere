//! Places where a dictation goes otherwise than usual, on the app's whole way
//! with the run by the rules deciding, each in one small workflow drawn by
//! hand beside the factory's (user, 2026-12-29: which test makes sense, and
//! why).

// What the page does, and nothing beside it.
use super::super::workflow_states::{drawn_on_the_page as edited, SWITCH};
use super::*;
use crate::profile_layers::Scope;
use crate::workflow::view::view;

const KEY: &str = "ctrl+f7";
const END: &str = "ctrl+f6";
const FOUR: Target = Target::New(3);
const FIVE: Target = Target::New(4);
const SIX: Target = Target::New(5);
const SEVEN: Target = Target::New(6);

fn starts(from: Target, keys: &str, to: Target) -> Edit {
    doing(exit(from, On::Press, keys, to), &[Action::StartRecording])
}

fn ends(from: Target, on: On, keys: &str, to: Target) -> Edit {
    let does = [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ];
    doing(exit(from, on, keys, to), &does)
}

/// Runs `check` on every system with a desk whose workflow has `edits`, and the
/// key that starts an ordinary dictation. Not on Linux where one of them is on
/// [`END`]: it registers no key a recording alone has, and the page says so.
fn each(edits: impl Fn() -> Vec<Edit>, check: impl Fn(Desk, &str, &str)) {
    let on_end =
        |edit: &Edit| matches!(edit, Edit::AddExit { keys: Some(keys), .. } if keys == END);
    let unheard_on_linux = edits().iter().any(on_end);
    everywhere(|platform, library, name| {
        if unheard_on_linux && platform == KeyPlatform::Linux {
            return;
        }
        let settings = factory(platform, library);
        let ordinary = known(&settings, platform).key;
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits(), platform);
        let desk = Desk::new(&settings, platform, library);
        check(desk, &ordinary, name);
    });
}

/// How many recordings began, and how many ended with their text, since asked
/// last.
fn came(desk: &mut Desk) -> (usize, usize) {
    let did = desk.did();
    let count = |what: &str| did.iter().filter(|did| did.starts_with(what)).count();
    (count("start_"), count("stop_"))
}

/// "Insert" on the overlay.
fn inserts(desk: &mut Desk, name: &str) {
    let offer = desk.control.as_ref().and_then(|control| control.offer);
    let turn = offer.unwrap_or_else(|| panic!("{name}: Insert is offered"));
    desk.command(Command::InsertRecording { turn });
}

/// Presses the key the recording was begun to end with, an ordinary end, then
/// "Insert": one of the three a person tries has to bring the text, once.
fn comes_to_an_end(desk: &mut Desk, ordinary: &str, name: &str) {
    desk.tap(KEY);
    if desk.records() {
        desk.tap(ordinary);
    }
    if desk.records() {
        inserts(desk, name);
    }
    assert!(!desk.records(), "{name}");
    assert_eq!(came(desk), (0, 1), "{name}: once, with its text");
    if desk.circle() != REST {
        desk.command(Command::ToRest);
    }
    assert_eq!(desk.circle(), REST, "{name}");
}

/// Holds that `keys`, held and let go of here, are the app's in front and do
/// nothing.
fn passes(desk: &mut Desk, keys: &str, name: &str) {
    let (at, records) = (desk.circle(), desk.records());
    assert!(!desk.keys().contains(&keys.to_string()), "{name}: {keys}");
    desk.did();
    desk.reached();
    desk.press(keys);
    desk.until(desk.now + 2 * 300);
    desk.release(keys);
    assert_eq!(desk.reached(), [keys], "{name}");
    assert_eq!(desk.did(), Vec::<String>::new(), "{name}: {keys}");
    assert_eq!((desk.circle(), desk.records()), (at, records), "{name}");
}

/// Holds that a dictation by tapping `key` begins and ends.
fn dictates(desk: &mut Desk, key: &str, name: &str) {
    desk.did();
    desk.tap(key);
    assert_eq!(came(desk), (1, 0), "{name}: {key} starts");
    desk.tap(key);
    assert_eq!(came(desk), (0, 1), "{name}: {key} ends");
    assert_eq!(desk.circle(), REST, "{name}: {key}");
}

/// The boxes of the running recording are deleted meanwhile, as by somebody who
/// dictates a name into the form: the state it stands in is gone, its text
/// must not be.
#[test]
fn a_recording_whose_boxes_are_deleted_still_ends_with_its_text() {
    everywhere(|platform, library, name| {
        let whole = factory(platform, library);
        let ordinary = known(&whole, platform).key;
        let edits = vec![
            starts(REST_, KEY, TWO),
            exit(TWO, On::Release, KEY, THREE),
            ends(THREE, On::Press, KEY, FOUR),
            exit(FOUR, On::Release, KEY, REST_),
        ];
        let settings = edited(&whole, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(KEY);
        assert_eq!(came(&mut desk), (1, 0), "{name}");
        desk.change(whole.clone());
        assert!(desk.records(), "{name}: the change stops nothing");
        comes_to_an_end(&mut desk, &ordinary, name);
        passes(&mut desk, KEY, name);
        dictates(&mut desk, &ordinary, name);
    });
}

/// In one state the same key starts and, pressed again, ends and leads back
/// there: the press that ends is a press of the key that starts, and it is
/// still down where that counts.
#[test]
fn the_press_that_ends_does_not_start_the_next_one() {
    each(
        || {
            vec![
                exit(REST_, On::Press, SWITCH, TWO),
                starts(TWO, KEY, THREE),
                exit(THREE, On::Release, KEY, FOUR),
                ends(FOUR, On::Press, KEY, TWO),
                exit(TWO, On::Press, END, FIVE),
                exit(FIVE, On::Release, END, REST_),
            ]
        },
        |mut desk, _, name| {
            desk.tap(SWITCH);
            let on = desk.circle();
            assert_ne!(on, REST, "{name}");
            for round in 0..3 {
                desk.tap(KEY);
                assert_eq!(came(&mut desk), (1, 0), "{name}, {round}");
                desk.press(KEY);
                desk.until(desk.now + 2 * 300);
                assert_eq!(came(&mut desk), (0, 1), "{name}, {round}: held");
                desk.release(KEY);
                assert_eq!(came(&mut desk), (0, 0), "{name}, {round}: let go of");
                assert!(!desk.records(), "{name}, {round}");
                assert_eq!(desk.circle(), on, "{name}, {round}");
            }
        },
    );
}

/// Escape while the key is held: its release is still to come and is drawn to
/// end and insert a recording there is no more.
#[test]
fn a_release_after_escape_inserts_nothing_and_the_next_press_starts() {
    each(
        || vec![starts(REST_, KEY, TWO), ends(TWO, On::Release, KEY, REST_)],
        |mut desk, _, name| {
            desk.press(KEY);
            desk.until(desk.now + 2 * 300);
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            desk.escape();
            assert!(!desk.records(), "{name}");
            desk.release(KEY);
            assert_eq!(came(&mut desk), (0, 0), "{name}: nothing comes");
            assert_eq!(desk.circle(), REST, "{name}");
            desk.press(KEY);
            desk.until(desk.now + 2 * 300);
            desk.release(KEY);
            assert_eq!(came(&mut desk), (1, 1), "{name}: the next one");
        },
    );
}

/// Let go of and pressed again before the hold time of the first press is over:
/// that time still runs and is none of the second press's.
#[test]
fn the_hold_time_of_a_press_let_go_of_does_not_count_for_the_next() {
    each(
        || {
            vec![
                starts(REST_, KEY, TWO),
                exit(TWO, On::Time, KEY, THREE),
                exit(TWO, On::Release, KEY, FOUR),
                ends(THREE, On::Release, KEY, REST_),
                exit(FOUR, On::Press, KEY, TWO),
            ]
        },
        |mut desk, _, name| {
            desk.press(KEY);
            let first = desk.now;
            desk.until(first + 100);
            desk.release(KEY);
            desk.press(KEY);
            let second = desk.now;
            // Past the first one's 300 ms, not past the second one's.
            desk.until(first + 350);
            assert!(desk.now < second + 250, "{name}: {first}, {second}");
            desk.release(KEY);
            assert!(desk.records(), "{name}: a tap, it runs on");
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            desk.press(KEY);
            desk.until(desk.now + 400);
            desk.release(KEY);
            assert_eq!(came(&mut desk), (0, 1), "{name}: held, it ends");
        },
    );
}

/// A key of one state is taken from every other app while it applies: left
/// registered it is missing there, taken off too early no dictation begins.
#[test]
fn the_key_of_a_state_is_given_back_once_the_state_is_over() {
    everywhere(|platform, library, name| {
        // Linux registers no key that only a recording has; the page says so.
        if platform == KeyPlatform::Linux {
            return;
        }
        let whole = factory(platform, library);
        let edits = vec![
            starts(REST_, KEY, TWO),
            exit(TWO, On::Release, KEY, THREE),
            ends(THREE, On::Press, END, FOUR),
            exit(FOUR, On::Release, END, REST_),
        ];
        let settings = edited(&whole, DEFAULT_PROFILE_ID, edits, platform);
        let factory_s = Desk::new(&whole, platform, library).keys();
        let mut desk = Desk::new(&settings, platform, library);
        let at_rest = desk.keys();
        let mut all = [factory_s.clone(), vec![KEY.to_string()]].concat();
        all.sort();
        assert_eq!(at_rest, all, "{name}: one key more at rest");
        for round in 0..2 {
            desk.tap(KEY);
            assert!(desk.keys().contains(&END.to_string()), "{name}, {round}");
            desk.tap(END);
            assert_eq!(came(&mut desk), (1, 1), "{name}, {round}");
            assert_eq!(desk.keys(), at_rest, "{name}, {round}: given back");
        }
        desk.change(whole.clone());
        assert_eq!(desk.keys(), factory_s, "{name}: the box is gone");
    });
}

/// DanyWhere starts anew while the key is held: where the workflow stands isn't
/// stored, but the key is down all the same, and its release comes to a run
/// that never heard it pressed.
#[test]
fn a_release_after_a_restart_does_nothing_and_the_next_press_starts() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let edits = vec![starts(REST_, KEY, TWO), ends(TWO, On::Release, KEY, REST_)];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        // Both by one clock.
        let new = Desk::new(&settings, platform, library);
        let mut desk = new.clone();
        desk.press(KEY);
        desk.until(desk.now + 2 * 300);
        assert!(desk.records(), "{name}");
        // The hand stays, everything of the app is new.
        desk.shared = new.shared;
        desk.older = new.older;
        desk.reported = new.reported;
        desk.board = new.board;
        desk.control = new.control;
        assert_eq!(desk.circle(), REST, "{name}: it begins at rest");
        desk.did();
        desk.release(KEY);
        assert_eq!(came(&mut desk), (0, 0), "{name}: let go of");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.press(KEY);
        desk.until(desk.now + 2 * 300);
        desk.release(KEY);
        assert_eq!(came(&mut desk), (1, 1), "{name}: the next one");
    });
}

/// A recording nobody can end, or a state nobody gets out of, would begin with
/// this press: it isn't DanyWhere's until the way is drawn to its end.
#[test]
fn a_press_that_leads_nowhere_is_the_apps_in_front() {
    let dead_ends: [fn() -> Vec<Edit>; 3] = [
        || vec![starts(REST_, KEY, TWO)],
        || vec![exit(REST_, On::Press, KEY, TWO)],
        // There is a way out, which leads back in.
        || {
            vec![
                exit(REST_, On::Press, KEY, TWO),
                exit(TWO, On::Release, KEY, TWO),
            ]
        },
    ];
    for edits in dead_ends {
        each(edits, |mut desk, ordinary, name| {
            passes(&mut desk, KEY, name);
            dictates(&mut desk, ordinary, name);
        });
    }
}

/// The only way out of a state is deleted while it applies: no key leads there
/// any more, but this run is there already.
#[test]
fn whoever_stands_in_a_state_whose_way_out_goes_gets_to_rest() {
    everywhere(|platform, library, name| {
        let whole = factory(platform, library);
        let ordinary = known(&whole, platform).key;
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, THREE),
            exit(THREE, On::Press, SWITCH, FOUR),
            exit(FOUR, On::Release, SWITCH, REST_),
        ];
        let settings = edited(&whole, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        let on = desk.circle();
        assert_ne!(on, REST, "{name}");
        desk.change(without(&settings, on, On::Press, SWITCH, platform));
        if desk.circle() != REST {
            desk.command(Command::ToRest);
        }
        assert_eq!(desk.circle(), REST, "{name}");
        passes(&mut desk, SWITCH, name);
        dictates(&mut desk, &ordinary, name);
    });
}

/// `settings` once the box of `keys` out of `from` is deleted on the page.
fn without(
    settings: &AppSettings,
    from: u32,
    on: On,
    keys: &str,
    platform: KeyPlatform,
) -> AppSettings {
    let is = |exit: &Exit| exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys);
    let found = exits(settings, platform).into_iter().find(is);
    let exit = found
        .unwrap_or_else(|| panic!("{on:?} {keys} in {from}"))
        .id;
    let gone = vec![Edit::RemoveExit { exit }];
    edited(settings, DEFAULT_PROFILE_ID, gone, platform)
}

/// A dictation begun with [`KEY`], still held as [`END`] ends it, with the
/// releases of the two drawn in one order, and in the other too where
/// `either`; let go of first, [`KEY`] leaves the end to [`END`] alone.
fn two_keys_down(either: bool) -> Vec<Edit> {
    let mut edits = vec![
        starts(REST_, KEY, TWO),
        exit(TWO, On::Release, KEY, SIX),
        ends(TWO, On::Press, END, THREE),
        exit(THREE, On::Release, KEY, FOUR),
        exit(FOUR, On::Release, END, REST_),
        ends(SIX, On::Press, END, FOUR),
    ];
    if either {
        edits.push(exit(THREE, On::Release, END, FIVE));
        edits.push(exit(FIVE, On::Release, KEY, REST_));
    }
    edits
}

/// Nobody can keep a hand from letting go: with both orders drawn each comes
/// to rest.
#[test]
fn two_keys_down_at_the_end_come_to_rest_in_either_order() {
    each(
        || two_keys_down(true),
        |mut desk, ordinary, name| {
            for order in [[KEY, END], [END, KEY]] {
                desk.press(KEY);
                desk.press(END);
                assert_eq!(came(&mut desk), (1, 1), "{name}, {order:?}");
                desk.release(order[0]);
                assert_ne!(desk.circle(), REST, "{name}, {order:?}: one is down");
                desk.release(order[1]);
                assert_eq!(desk.circle(), REST, "{name}, {order:?}");
            }
            dictates(&mut desk, ordinary, name);
        },
    );
}

/// With one order drawn, the other would wait for a release that has been: the
/// end isn't there while both would be down, and is once the first is up.
#[test]
fn an_end_that_one_order_of_letting_go_leads_nowhere_from_waits_for_the_first_key() {
    each(
        || two_keys_down(false),
        |mut desk, ordinary, name| {
            desk.press(KEY);
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            passes(&mut desk, END, name);
            desk.release(KEY);
            desk.tap(END);
            assert_eq!(came(&mut desk), (0, 1), "{name}");
            assert_eq!(desk.circle(), REST, "{name}");
            dictates(&mut desk, ordinary, name);
        },
    );
}

/// [`KEY`] records while it is held, and going up drops that.
fn dropped_going_up() -> Vec<Edit> {
    let drops = exit(TWO, On::Release, KEY, REST_);
    vec![
        starts(REST_, KEY, TWO),
        doing(drops, &[Action::DiscardRecording]),
    ]
}

/// [`dropped_going_up`], where `other` brings the text while [`KEY`] is held, or
/// leads to where that one drops nothing more, and ends it the next time.
fn or_ended_by(other: &str, next_time: bool) -> Vec<Edit> {
    let both_up = if next_time { SIX } else { REST_ };
    let mut edits = dropped_going_up();
    edits.push(match next_time {
        true => exit(TWO, On::Press, other, THREE),
        false => ends(TWO, On::Press, other, THREE),
    });
    edits.extend([
        exit(THREE, On::Release, KEY, FOUR),
        exit(THREE, On::Release, other, FIVE),
        exit(FOUR, On::Release, other, both_up),
        exit(FIVE, On::Release, KEY, both_up),
    ]);
    if next_time {
        edits.push(ends(SIX, On::Press, other, SEVEN));
        edits.push(exit(SEVEN, On::Release, other, REST_));
    }
    edits
}

/// Held to speak, another key brings the text and letting go drops it: what is
/// drawn leads to rest with no key down and nothing recorded, so it runs, and the
/// page only gives a hint (user, 2026-12-29: DanyWhere assumes nothing).
#[test]
fn a_held_key_that_drops_going_up_records_where_another_way_brings_the_text() {
    everywhere(|platform, library, name| {
        let whole = factory(platform, library);
        let other = known(&whole, platform).key;
        for next_time in [false, true] {
            let name = format!("{name}, the next time: {next_time}");
            let edits = or_ended_by(&other, next_time);
            let settings = edited(&whole, DEFAULT_PROFILE_ID, edits, platform);
            let mut desk = Desk::new(&settings, platform, library);
            let holds = |desk: &mut Desk| {
                desk.press(KEY);
                desk.until(desk.now + 2 * 300);
                assert_eq!(came(desk), (1, 0), "{name}: it records");
            };
            holds(&mut desk);
            desk.tap(&other);
            assert_eq!(desk.records(), next_time, "{name}");
            desk.release(KEY);
            if next_time {
                desk.tap(&other);
            }
            assert_eq!(came(&mut desk), (0, 1), "{name}: its text comes");
            assert_eq!(desk.circle(), REST, "{name}");
            holds(&mut desk);
            desk.release(KEY);
            assert!(!desk.records(), "{name}: dropped");
            assert_eq!(came(&mut desk), (0, 0), "{name}: with no text");
            assert_eq!(desk.circle(), REST, "{name}");
            dictates(&mut desk, &other, &name);

            let page = view(&settings, &Scope::Defaults, platform, false).expect("a picture");
            assert_eq!(page.not_running, [], "{name}: nothing is missing");
            let hints = page.hints.iter();
            let hints = hints.map(|hint| (hint.code.as_str(), hint.error, hint.keys.as_deref()));
            let hints: Vec<_> = hints.filter(|(_, _, keys)| *keys == Some(KEY)).collect();
            assert_eq!(hints, [("release-drops", false, Some(KEY))], "{name}");
        }
    });
}

/// Where no way at all brings the text, nothing begins, and the key is the app's
/// in front.
#[test]
fn a_held_key_that_every_way_drops_what_it_records_of_begins_nothing() {
    each(dropped_going_up, |mut desk, ordinary, name| {
        passes(&mut desk, KEY, name);
        dictates(&mut desk, ordinary, name);
    });
}

/// Held past its hold time, the key ends as it goes up, but nothing is drawn
/// for a tap: one would leave a recording behind that no key ends. Another end
/// there, and the start is there again, held or tapped.
#[test]
fn a_start_whose_tap_leads_nowhere_waits_for_an_end_of_the_tap() {
    let held = || {
        vec![
            starts(REST_, KEY, TWO),
            exit(TWO, On::Time, KEY, THREE),
            ends(THREE, On::Release, KEY, REST_),
        ]
    };
    each(held, |mut desk, ordinary, name| {
        passes(&mut desk, KEY, name);
        dictates(&mut desk, ordinary, name);
    });
    let tapped_too = || {
        let ends = vec![
            ends(TWO, On::Press, END, FOUR),
            exit(FOUR, On::Release, END, REST_),
        ];
        [held(), ends].concat()
    };
    each(tapped_too, |mut desk, _, name| {
        desk.press(KEY);
        desk.until(desk.now + 2 * 300);
        desk.release(KEY);
        assert_eq!(came(&mut desk), (1, 1), "{name}: held");
        desk.tap(KEY);
        desk.tap(END);
        assert_eq!(came(&mut desk), (1, 1), "{name}: tapped");
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// Two keys lead into one recording that only the release of the first ends:
/// begun with the other it would never end.
#[test]
fn a_start_whose_end_waits_for_the_key_of_another_is_the_apps_in_front() {
    each(
        || {
            vec![
                starts(REST_, KEY, TWO),
                starts(REST_, SWITCH, TWO),
                ends(TWO, On::Release, KEY, REST_),
            ]
        },
        |mut desk, _, name| {
            passes(&mut desk, SWITCH, name);
            desk.press(KEY);
            desk.until(desk.now + 2 * 300);
            desk.release(KEY);
            assert_eq!(came(&mut desk), (1, 1), "{name}");
            assert_eq!(desk.circle(), REST, "{name}");
        },
    );
}

/// Two ways into one state, one with a recording and one without: what ends it
/// there has nothing to end on the second, which is no way then.
#[test]
fn a_way_without_a_recording_to_where_one_is_ended_is_the_apps_in_front() {
    each(
        || {
            vec![
                starts(REST_, KEY, TWO),
                exit(REST_, On::Press, SWITCH, TWO),
                ends(TWO, On::Press, END, THREE),
                exit(THREE, On::Release, END, REST_),
            ]
        },
        |mut desk, _, name| {
            passes(&mut desk, SWITCH, name);
            desk.tap(KEY);
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            desk.tap(END);
            assert_eq!(came(&mut desk), (0, 1), "{name}");
            assert_eq!(desk.circle(), REST, "{name}");
        },
    );
}

/// The same two, and a box from there to rest that ends no recording: during
/// one its key is the app's in front, or it would cut the dictation off.
#[test]
fn a_box_to_rest_that_ends_no_recording_is_the_apps_in_front_during_one() {
    const LEAVES: &str = "ctrl+f8";
    each(
        || {
            vec![
                starts(REST_, KEY, TWO),
                exit(REST_, On::Press, SWITCH, TWO),
                ends(TWO, On::Press, END, THREE),
                exit(THREE, On::Release, END, REST_),
                exit(TWO, On::Press, LEAVES, FOUR),
                exit(FOUR, On::Release, LEAVES, REST_),
            ]
        },
        |mut desk, _, name| {
            desk.tap(KEY);
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            passes(&mut desk, LEAVES, name);
            desk.tap(END);
            assert_eq!(came(&mut desk), (0, 1), "{name}");
            assert_eq!(desk.circle(), REST, "{name}");
        },
    );
}

/// The same two, and another way out: that a box there can't happen on this
/// way leaves the way as good as it is.
#[test]
fn a_way_with_another_way_out_stays_whatever_cannot_happen_there() {
    each(
        || {
            vec![
                starts(REST_, KEY, TWO),
                starts(REST_, SWITCH, TWO),
                ends(TWO, On::Release, KEY, REST_),
                ends(TWO, On::Press, END, THREE),
                exit(THREE, On::Release, END, REST_),
            ]
        },
        |mut desk, _, name| {
            desk.tap(SWITCH);
            assert_eq!(came(&mut desk), (1, 0), "{name}");
            assert!(desk.records(), "{name}: let go of, it runs on");
            desk.tap(END);
            assert_eq!(came(&mut desk), (0, 1), "{name}");
            assert_eq!(desk.circle(), REST, "{name}");
            desk.press(KEY);
            desk.release(KEY);
            assert_eq!(came(&mut desk), (1, 1), "{name}: the first as drawn");
        },
    );
}

/// One key starts, and only one of the two ways on from there comes to an end:
/// the start is there for it, and the other's event leads nobody astray, be it
/// the hold time or the release.
#[test]
fn of_two_ways_on_from_a_start_the_one_that_ends_is_there_alone() {
    let tapped = || {
        vec![
            starts(REST_, KEY, TWO),
            exit(TWO, On::Time, KEY, SIX),
            exit(TWO, On::Release, KEY, THREE),
            ends(THREE, On::Press, KEY, FOUR),
            exit(FOUR, On::Release, KEY, REST_),
        ]
    };
    each(tapped, |mut desk, _, name| {
        dictates(&mut desk, KEY, name);
        desk.press(KEY);
        desk.until(desk.now + 2 * 300);
        desk.release(KEY);
        assert_eq!(came(&mut desk), (1, 0), "{name}: held");
        desk.tap(KEY);
        assert_eq!(came(&mut desk), (0, 1), "{name}: and ended by a tap");
        assert_eq!(desk.circle(), REST, "{name}");
    });
    let let_go = || {
        vec![
            starts(REST_, KEY, TWO),
            exit(TWO, On::Release, KEY, SIX),
            ends(TWO, On::Press, END, FOUR),
            exit(FOUR, On::Release, END, REST_),
        ]
    };
    each(let_go, |mut desk, _, name| {
        desk.tap(KEY);
        assert_eq!(came(&mut desk), (1, 0), "{name}");
        desk.tap(END);
        assert_eq!(came(&mut desk), (0, 1), "{name}: let go of, it still ends");
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// A dictation whose end is drawn, and the release behind the end only where
/// `whole`.
fn ended_by_a_tap(whole: bool) -> Vec<Edit> {
    let mut edits = vec![
        starts(REST_, KEY, TWO),
        exit(TWO, On::Release, KEY, THREE),
        ends(THREE, On::Press, KEY, FOUR),
    ];
    if whole {
        edits.push(exit(FOUR, On::Release, KEY, REST_));
    }
    edits
}

/// The end is there, but nothing leads on behind it: that takes the start
/// along, two boxes back, until another end comes to rest.
#[test]
fn a_start_goes_with_its_last_good_end_and_comes_back_with_another() {
    each(
        || ended_by_a_tap(false),
        |mut desk, ordinary, name| {
            passes(&mut desk, KEY, name);
            dictates(&mut desk, ordinary, name);
        },
    );
    let another = || {
        let end = vec![
            ends(THREE, On::Press, END, FIVE),
            exit(FIVE, On::Release, END, REST_),
        ];
        [ended_by_a_tap(false), end].concat()
    };
    each(another, |mut desk, _, name| {
        desk.tap(KEY);
        assert_eq!(came(&mut desk), (1, 0), "{name}");
        passes(&mut desk, KEY, name);
        desk.tap(END);
        assert_eq!(came(&mut desk), (0, 1), "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
    });
}

/// The factory's only end by a key on another one, whose release nobody drew,
/// and no key that goes on to a spoken instruction, whose end is one too: a
/// command from outside would still end what the start key begins, and no key
/// would.
#[test]
fn a_start_only_a_command_ends_is_the_apps_in_front() {
    everywhere(|platform, library, name| {
        // It registers no key a recording alone has, and the page says so.
        if platform == KeyPlatform::Linux {
            return;
        }
        let whole = factory(platform, library);
        let ordinary = known(&whole, platform);
        let goes_on = |exit: &Exit| {
            let mut steps = exit.steps.iter();
            steps.any(|step| step.action == Action::StartInstruction)
        };
        let cuts = exits(&whole, platform).into_iter().filter(goes_on);
        let mut edits: Vec<Edit> = cuts
            .map(|exit| Edit::RemoveExit { exit: exit.id })
            .collect();
        assert!(!edits.is_empty(), "{name}: it has some");
        edits.push(Edit::ChangeKey {
            exits: vec![ordinary.end.id.clone()],
            keys: END.to_string(),
        });
        let settings = edited(&whole, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        passes(&mut desk, &ordinary.key, name);
        desk.change(whole);
        dictates(&mut desk, &ordinary.key, name);
    });
}

/// What was reckoned and registered before a change is over with it: the box
/// drawn last makes the way work at once, and its deletion ends that at once.
#[test]
fn the_missing_box_makes_a_way_work_without_a_restart() {
    everywhere(|platform, library, name| {
        let factory = factory(platform, library);
        let drawn = |whole| {
            edited(
                &factory,
                DEFAULT_PROFILE_ID,
                ended_by_a_tap(whole),
                platform,
            )
        };
        let mut desk = Desk::new(&drawn(false), platform, library);
        for _ in 0..2 {
            passes(&mut desk, KEY, name);
            desk.change(drawn(true));
            dictates(&mut desk, KEY, name);
            desk.change(drawn(false));
        }
        passes(&mut desk, KEY, name);
    });
}

/// One state, one key, two answers: with [`KEY`] still down [`END`] comes to
/// rest, once it is up the way behind [`END`] waits for it in vain.
#[test]
fn a_key_ends_on_one_way_into_a_state_and_is_the_apps_on_the_other() {
    each(
        || {
            vec![
                starts(REST_, KEY, TWO),
                ends(TWO, On::Press, END, THREE),
                exit(THREE, On::Release, KEY, FOUR),
                exit(FOUR, On::Release, END, REST_),
                exit(THREE, On::Release, END, FIVE),
                exit(FIVE, On::Release, KEY, REST_),
                ends(TWO, On::Press, KEY, FIVE),
            ]
        },
        |mut desk, _, name| {
            for round in 0..2 {
                desk.press(KEY);
                desk.press(END);
                assert_eq!(came(&mut desk), (1, 1), "{name}, {round}: held");
                desk.release(END);
                desk.release(KEY);
                assert_eq!(desk.circle(), REST, "{name}, {round}");

                desk.tap(KEY);
                assert_eq!(came(&mut desk), (1, 0), "{name}, {round}");
                passes(&mut desk, END, name);
                desk.tap(KEY);
                assert_eq!(came(&mut desk), (0, 1), "{name}, {round}: tapped");
                assert_eq!(desk.circle(), REST, "{name}, {round}");
            }
        },
    );
}

/// Started anew with a half-drawn way in the file: the key lists know nothing
/// of what was changed beside it, so if they ran, [`KEY`] would be missing.
#[test]
fn what_was_changed_runs_after_a_restart_beside_a_half_drawn_way() {
    each(
        || [ended_by_a_tap(true), vec![starts(REST_, SWITCH, FIVE)]].concat(),
        |mut desk, ordinary, name| {
            dictates(&mut desk, KEY, name);
            passes(&mut desk, SWITCH, name);
            dictates(&mut desk, ordinary, name);
        },
    );
}

/// The release behind its end is deleted while the dictation runs: the end is
/// still in the picture, and no more in the run.
#[test]
fn a_recording_whose_end_stops_working_still_ends_with_its_text() {
    everywhere(|platform, library, name| {
        let whole = factory(platform, library);
        let ordinary = known(&whole, platform).key;
        let settings = edited(&whole, DEFAULT_PROFILE_ID, ended_by_a_tap(true), platform);
        let of_key = |exit: &Exit| exit.keys.as_deref() == Some(KEY) && exit.on == On::Release;
        let last = exits(&settings, platform).into_iter();
        let last = last.filter(of_key).find(|exit| exit.to == REST);
        let from = last.expect("the release behind the end").from;
        let less = without(&settings, from, On::Release, KEY, platform);

        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(KEY);
        assert_eq!(came(&mut desk), (1, 0), "{name}");
        desk.change(less);
        assert!(desk.records(), "{name}: the change stops nothing");
        comes_to_an_end(&mut desk, &ordinary, name);
        passes(&mut desk, KEY, name);
        dictates(&mut desk, &ordinary, name);
    });
}

/// [`SWITCH`], tapped, leads to the state [`TWO`] and, tapped again, back.
fn state_on_a_key() -> Vec<Edit> {
    let (on, off) = (Target::New(6), Target::New(7));
    vec![
        exit(REST_, On::Press, SWITCH, on),
        exit(on, On::Release, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, off),
        exit(off, On::Release, SWITCH, REST_),
    ]
}

/// [`KEY`] starts at `at` by a tap and by holding it, and its next tap ends.
fn tapped_or_held(at: Target) -> Vec<Edit> {
    let starts = |on: On, to: Target| doing(exit(THREE, on, KEY, to), &[Action::StartRecording]);
    vec![
        exit(at, On::Press, KEY, THREE),
        starts(On::Time, FOUR),
        starts(On::Release, FIVE),
        exit(FOUR, On::Release, KEY, FIVE),
        ends(FIVE, On::Press, KEY, SIX),
        exit(SIX, On::Release, KEY, at),
    ]
}

/// Held, let go of and only then cancelled: the state the recording began in
/// waits for a release that has already come, and nobody lets go again.
#[test]
fn a_key_that_starts_tapped_and_held_starts_again_after_a_cancel() {
    for from_rest in [true, false] {
        let edits = || match from_rest {
            true => tapped_or_held(REST_),
            false => [state_on_a_key(), tapped_or_held(TWO)].concat(),
        };
        each(edits, |mut desk, _, name| {
            if !from_rest {
                desk.tap(SWITCH);
            }
            let (at, keys) = (desk.circle(), desk.keys());
            for round in 0..2 {
                let name = format!("{name}, {at}, {round}");
                desk.press(KEY);
                desk.until(desk.now + 2 * 300);
                desk.release(KEY);
                assert!(desk.records(), "{name}: it records on");
                desk.command(Command::Cancel);
                assert!(!desk.records(), "{name}");
                assert_eq!(came(&mut desk), (1, 0), "{name}: no other one");
                assert_eq!((desk.circle(), desk.keys()), (at, keys.clone()), "{name}");
                desk.tap(KEY);
                assert_eq!(came(&mut desk), (1, 0), "{name}: it starts again");
                desk.tap(KEY);
                assert_eq!(came(&mut desk), (0, 1), "{name}: and ends");
                assert_eq!(desk.circle(), at, "{name}");
            }
        });
    }
}

/// The state lasts while [`SWITCH`] is down, and the recording ends directly in
/// it: let go of meanwhile, after the key of the recording, it isn't down there
/// any more, and the next press of each key does what it did before, whether
/// holding [`KEY`] began the recording or a tap. Another way leads on from
/// there too, or nothing would run that ends in it.
#[test]
fn an_end_in_a_state_whose_key_went_up_second_leads_out_of_it() {
    let edits = || {
        let starts = |on: On| doing(exit(THREE, on, KEY, FOUR), &[Action::StartRecording]);
        vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            exit(TWO, On::Press, KEY, THREE),
            starts(On::Time),
            starts(On::Release),
            ends(FOUR, On::Press, KEY, TWO),
            exit(TWO, On::Press, SWITCH, FIVE),
            exit(FIVE, On::Release, SWITCH, REST_),
        ]
    };
    each(edits, |mut desk, _, name| {
        let keys = desk.keys();
        for (round, held) in [true, false, true, false].into_iter().enumerate() {
            let name = format!("{name}, {round}, held: {held}");
            desk.press(SWITCH);
            assert_ne!(desk.circle(), REST, "{name}");
            desk.press(KEY);
            if held {
                desk.until(desk.now + 2 * 300);
            }
            desk.release(KEY);
            desk.release(SWITCH);
            assert!(desk.records(), "{name}: it records on");
            desk.tap(KEY);
            assert_eq!(came(&mut desk), (1, 1), "{name}: once, with its text");
            assert!(!desk.records(), "{name}");
            assert_eq!((desk.circle(), desk.keys()), (REST, keys.clone()), "{name}");
        }
    });
}

/// The key of a dictation that runs is changed from a tap to holding it. By
/// the rules (`edit`) the recording ends in the workflow it began in, with its
/// text; then the changed one applies, and that begins at rest, not in the
/// state the recording was started from.
#[test]
fn a_workflow_changed_during_a_dictation_applies_after_it_from_rest_on() {
    everywhere(|platform, library, name| {
        let whole = factory(platform, library);
        let with = |edits: Vec<Edit>| {
            let edits = [state_on_a_key(), edits].concat();
            edited(&whole, DEFAULT_PROFILE_ID, edits, platform)
        };
        let tapped = with(vec![
            starts(TWO, KEY, THREE),
            exit(THREE, On::Release, KEY, FOUR),
            ends(FOUR, On::Press, KEY, FIVE),
            exit(FIVE, On::Release, KEY, TWO),
        ]);
        let held = with(vec![
            starts(TWO, KEY, THREE),
            ends(THREE, On::Release, KEY, TWO),
        ]);
        for changes in [false, true] {
            let name = format!("{name}, changes {changes}");
            let mut desk = Desk::new(&tapped, platform, library);
            desk.tap(SWITCH);
            let on = desk.circle();
            assert_ne!(on, REST, "{name}");
            desk.tap(KEY);
            if changes {
                desk.change(held.clone());
            }
            assert!(desk.records(), "{name}: the change stops nothing");
            desk.tap(KEY);
            assert_eq!(came(&mut desk), (1, 1), "{name}: once, with its text");
            assert!(!desk.records(), "{name}");
            let then = if changes { REST } else { on };
            assert_eq!(desk.circle(), then, "{name}");
            if changes {
                desk.tap(SWITCH);
                desk.press(KEY);
                desk.until(desk.now + 2 * 300);
                desk.release(KEY);
                assert_eq!(came(&mut desk), (1, 1), "{name}: held, as changed");
            }
        }
    });
}

/// Two profiles whose workflows are drawn alike, each with ids of its own: the
/// one that comes to the front in the middle of a dictation is followed by its
/// own, though the other one's was used before.
#[test]
fn a_dictation_follows_the_profile_in_front_and_none_that_is_drawn_alike() {
    everywhere(|platform, library, name| {
        let mut settings = factory(platform, library);
        settings.profiles.clear();
        for id in ["second", "third"] {
            let own_ids = |values: &mut ProfileValues| {
                for key in &mut values.hold_keys {
                    key.id = format!("{}_{id}", key.id);
                }
            };
            let profile = crate::profiles::profile_for_test(&settings, id, id, own_ids);
            settings.profiles.push(profile);
        }
        stored::settle(&mut settings, platform, None);
        let longer = vec![Edit::SetHoldMs { ms: 350 }];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, longer, platform);
        let mut desk = Desk::new(&settings, platform, library);
        let hold = settings.hold_keys[0].shortcut.clone();
        desk.profile(Some("second"));
        dictates(&mut desk, &known(&settings, platform).key, name);
        desk.profile(None);
        desk.press(&hold);
        desk.until(desk.now + 2 * 350);
        assert!(desk.records(), "{name}");
        desk.profile(Some("third"));
        desk.release_after(0, &hold);
        let followed = desk.shared.app().followed.clone().expect("it records");
        let id = followed.kept.values.hold_keys[0].id.clone();
        assert_eq!(followed.layer, "third", "{name}");
        assert!(id.ends_with("_third"), "{name}: {id}");
    });
}
