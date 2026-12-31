//! Two start keys right after each other, the first one held back from the app
//! in front: what begins is what the picture shows in the state with that key
//! down, though the keyboard library says that it was a tap before it says
//! which key made it one. And a tap by itself counts as it is told, not a
//! moment later. Every case on the app's whole way, on every system with every
//! keyboard library: only handy-keys on macOS holds a key back, everywhere else
//! the first key's recording shows at once and another start does nothing.

use super::super::today::HOLD_MS;
use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::super::workflow_states::drawn_on_the_page;
use super::super::workflow_taken_down::{
    boxes_at_rest, end, settled, start, stored_on, without_box,
};
use super::*;

/// Holds a recording that begins secretly.
const FIRST: &str = "ctrl+f10";
/// Its press starts a recording beside [`FIRST`] alone, and [`END`] ends it.
const TAPPED: &str = "ctrl+f7";
/// Holds one that begins secretly, beside [`FIRST`] alone.
const HELD: &str = "ctrl+f8";
/// The same, at rest too.
const AT_REST: &str = "ctrl+f6";
const END: &str = "ctrl+e";
const RETURN: &str = "return";

/// As measured in the app ([`super::next_dictation`]).
const PASS_MS: u64 = 15;

/// The lists' workflow with the transition at rest taken away of [`TAPPED`] and
/// [`HELD`], whose ones beside [`FIRST`] stay.
fn settings(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    settings_but(&[TAPPED, HELD], platform, library)
}

/// The same with that of `gone` taken away.
fn settings_but(
    gone: &[&str],
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let mut lists = stored_on(platform, library);
    lists.start_keys = vec![start("tapped", TAPPED)];
    lists.hold_keys = vec![
        end("first", FIRST),
        end("held", HELD),
        end("at_rest", AT_REST),
    ];
    lists.end_keys = vec![end("end", END)];
    let whole = settled(lists, platform);
    let at_rest = boxes_at_rest(&whole, platform).into_iter();
    let gone = at_rest.filter(|(_, keys)| gone.contains(&keys.as_str()));
    gone.fold(whole, |settings, (exit, _)| {
        without_box(&settings, &exit, platform)
    })
}

/// What came of it: what was carried out, by its first word, the keys that
/// reached the app in front after a colon, and whether it records still.
fn came(desk: &mut Desk) -> String {
    let did = desk.did();
    let did = did.iter().map(|did| match did.split_once('_') {
        Some((first, _)) => first,
        None => did,
    });
    let did: Vec<&str> = did.collect();
    let records = if desk.records() { " …" } else { "" };
    format!("{}: {}{records}", did.join(" "), desk.reached().join(" "))
}

type Plays = Box<dyn Fn(&mut Desk) -> Vec<String>>;

/// A case, what comes of it moment by moment where the library holds the first
/// key back, and where nobody does.
struct Case {
    name: String,
    plays: Plays,
    held_back: Vec<&'static str>,
    shows: Vec<&'static str>,
}

fn case(
    name: impl Into<String>,
    plays: impl Fn(&mut Desk) -> Vec<String> + 'static,
    held_back: &[&'static str],
    shows: &[&'static str],
) -> Case {
    Case {
        name: name.into(),
        plays: Box::new(plays),
        held_back: held_back.to_vec(),
        shows: shows.to_vec(),
    }
}

/// [`FIRST`], down for so long: what came by the moment its release is told,
/// before any time passes.
fn first_for(desk: &mut Desk, ms: u64) -> String {
    desk.press_after(100, FIRST);
    desk.release_after(ms, FIRST);
    came(desk)
}

/// `next` pressed `after` ms after the press of [`FIRST`], which goes up later.
fn beside(desk: &mut Desk, after: u64, next: &str) -> String {
    desk.press_after(100, FIRST);
    desk.press_after(after, next);
    came(desk)
}

/// What comes of it once so many ms passed.
fn later(desk: &mut Desk, ms: u64) -> String {
    desk.until(desk.now + ms);
    came(desk)
}

const DROPS: &str = "start discard pass: ctrl+f10";
const NOTHING: &str = ": ";

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for ms in [1, 80, HOLD_MS - 1] {
        cases.push(case(
            format!("tapped for {ms} ms"),
            move |desk| vec![first_for(desk, ms), later(desk, 500)],
            &[DROPS, NOTHING],
            &["start:  …", "discard: "],
        ));
    }
    cases.push(case(
        "held for its hold time",
        |desk| vec![first_for(desk, HOLD_MS), later(desk, 49), later(desk, 1)],
        &["start reveal stop: ", NOTHING, NOTHING],
        &["start:  …", ":  …", "stop: "],
    ));
    // Every gap on both sides of what counts as the same moment.
    for gap in [0, 1, 2, 3, 10, 49, 50] {
        cases.push(case(
            format!("tapped, ↩ {gap} ms after its release"),
            move |desk| {
                let first = first_for(desk, 80);
                desk.press_after(gap, RETURN);
                desk.release_after(60, RETURN);
                vec![first, later(desk, 500)]
            },
            &[DROPS, ": return"],
            &["start:  …", "discard: return"],
        ));
    }
    // Pressed after the first one went up, however soon: at rest already.
    for gap in [2, 3, 10] {
        cases.push(case(
            format!("tapped, a start to hold {gap} ms after its release"),
            move |desk| {
                let first = first_for(desk, 80);
                desk.press_after(gap, HELD);
                vec![first, came(desk)]
            },
            &[DROPS, NOTHING],
            &["start:  …", ": ctrl+f8 …"],
        ));
    }
    cases.push(case(
        "a cancel between the two",
        |desk| {
            let first = first_for(desk, 80);
            desk.command(Command::Cancel);
            desk.did();
            desk.press_after(0, HELD);
            vec![first, came(desk)]
        },
        &[DROPS, NOTHING],
        &["start:  …", ": ctrl+f8"],
    ));
    cases.push(case(
        "↩ while the first is down",
        |desk| {
            let first = beside(desk, 40, RETURN);
            desk.release_after(40, FIRST);
            desk.release_after(40, RETURN);
            vec![first, later(desk, 500)]
        },
        &["start discard pass: ctrl+f10 return", NOTHING],
        &["start: return …", "discard: "],
    ));
    cases.push(case(
        "a start to hold before the system hears its key",
        |desk| {
            let first = beside(desk, PASS_MS - 1, HELD);
            desk.release_after(40, HELD);
            desk.release_after(40, FIRST);
            vec![first, later(desk, 500)]
        },
        &["start discard pass: ctrl+f10 ctrl+f8", NOTHING],
        &["start: ctrl+f8 …", "discard: "],
    ));
    for after in [PASS_MS, 40, HOLD_MS - 1] {
        // A key that is down at its hold time where nothing is held back.
        let up = match after + 40 >= HOLD_MS {
            true => "stop: ",
            false => "discard: ",
        };
        cases.push(case(
            format!("a start to tap after {after} ms"),
            move |desk| {
                let first = beside(desk, after, TAPPED);
                desk.release_after(40, FIRST);
                desk.release_after(40, TAPPED);
                let runs = later(desk, 1_000);
                desk.press_after(0, END);
                desk.release_after(80, END);
                vec![first, runs, later(desk, 100)]
            },
            &["start discard pass start: ctrl+f10 …", ":  …", "stop: "],
            &["start: ctrl+f7 …", up, ": ctrl+e"],
        ));
        for (keys, others) in [(HELD, "start: ctrl+f8 …"), (AT_REST, "start:  …")] {
            cases.push(case(
                format!("{keys} to hold after {after} ms, held"),
                move |desk| {
                    let first = beside(desk, after, keys);
                    desk.release_after(40, FIRST);
                    let shows = later(desk, 400);
                    desk.release_after(500, keys);
                    vec![first, shows, later(desk, 100)]
                },
                &[
                    "start discard pass start: ctrl+f10 …",
                    "reveal:  …",
                    "stop: ",
                ],
                &[others, up, NOTHING],
            ));
        }
        let up = match after + 80 >= HOLD_MS {
            true => "stop: ",
            false => "discard: ",
        };
        cases.push(case(
            format!("a start to hold after {after} ms, tapped"),
            move |desk| {
                let first = beside(desk, after, HELD);
                desk.release_after(40, HELD);
                let second = came(desk);
                desk.release_after(40, FIRST);
                vec![first, second, later(desk, 500)]
            },
            &[
                "start discard pass start: ctrl+f10 …",
                "discard pass: ctrl+f8",
                NOTHING,
            ],
            &["start: ctrl+f8 …", ":  …", up],
        ));
    }
    cases.push(case(
        "a start once the first is held",
        |desk| {
            let first = beside(desk, HOLD_MS, TAPPED);
            desk.release_after(40, TAPPED);
            desk.release_after(40, FIRST);
            vec![first, later(desk, 500)]
        },
        &["start reveal:  …", "stop: "],
        &["start: ctrl+f7 …", "stop: "],
    ));
    cases
}

#[test]
fn what_begins_is_what_the_picture_shows() {
    let mut wrong = Vec::new();
    let mut played = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let settings = settings(platform, library);
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            desk.shared.app().pass_takes_ms = PASS_MS;
            desk.tells_passes = true;
            let holds_back = (platform, library) == (KeyPlatform::Macos, LIBRARIES[0]);
            for case in cases() {
                let found = (case.plays)(&mut desk.clone());
                let expected = match holds_back {
                    true => &case.held_back,
                    false => &case.shows,
                };
                played += 1;
                let (system, library) = (system_name(platform), library_name(library));
                let name = format!("{system} with {library}, {}", case.name);
                if found == *expected {
                    println!("as expected | {name} | {found:?}");
                } else {
                    println!("OTHERWISE   | {name} | {found:?} instead of {expected:?}");
                    wrong.push(name);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {played}: {wrong:#?}", wrong.len());
}

/// The desk at rest on macOS, where handy-keys holds [`FIRST`] back.
fn holding_back(settings: &AppSettings) -> Desk {
    let mut desk = Desk::new(settings, KeyPlatform::Macos, LIBRARIES[0]).by_rules();
    desk.tells_passes = true;
    desk
}

/// The keys of the state a tap leads to are registered with the tap, however
/// little time passes.
#[test]
fn a_tap_by_itself_changes_the_keys_registered_at_once() {
    let mut desk = holding_back(&settings(KeyPlatform::Macos, LIBRARIES[0]));
    let at_rest = desk.keys();
    desk.press_after(100, FIRST);
    assert!(desk.keys().contains(&HELD.to_string()));
    desk.release_after(80, FIRST);
    assert_eq!(desk.keys(), at_rest);
}

/// The microphone of the recording a tap drops is closed on the thread that hears
/// the keys, and the keys at rest are asked for before that: a key pressed right
/// after the tap must find its shortcut.
#[test]
fn a_tap_asks_for_the_keys_at_rest_before_the_microphone_closes() {
    const CLOSES_MS: u64 = 30;
    let mut desk = holding_back(&settings(KeyPlatform::Macos, LIBRARIES[0]));
    let at_rest = desk.keys();
    desk.shared.app().pass_takes_ms = PASS_MS;
    desk.shared.app().discard_takes_ms = CLOSES_MS;
    desk.press_after(100, FIRST);
    desk.until(desk.now + PASS_MS);
    assert_ne!(desk.keys(), at_rest);
    desk.release_after(40, FIRST);
    // Down for 55 ms, and the microphone is closed.
    assert_eq!(desk.now, 100 + PASS_MS + 40 + CLOSES_MS);
    desk.until(desk.now);
    assert_eq!(desk.keys(), at_rest, "registered while it closes");
}

/// The second key is registered from its press to its release: its key taken off
/// with the first one's tap, though only for a moment, would never go up.
#[test]
fn a_key_that_makes_another_a_tap_stays_registered() {
    let mut desk = holding_back(&settings(KeyPlatform::Macos, LIBRARIES[0]));
    desk.press_after(100, FIRST);
    let id = desk.hears(HELD).expect("its transition runs").id;
    desk.shared.app().passes.clear();
    desk.press_after(40, HELD);
    let passes = desk.shared.app().passes.clone();
    let taken_off = passes.iter().any(|(off, _)| off.contains(&id));
    assert!(!taken_off, "{passes:?}");
    assert!(desk.hears(HELD).is_some());
}

/// A key that starts a recording beside the first one holds it as one pressed at
/// rest does: neither says that it runs on without its key.
#[test]
fn a_key_holds_beside_another_as_at_rest() {
    let desk = holding_back(&settings(KeyPlatform::Macos, LIBRARIES[0]));
    let phases = |mut desk: Desk, keys: &str| {
        desk.press_after(40, keys);
        let mut phases = vec![desk.phase()];
        for ms in [HOLD_MS - 1, 1, 200] {
            desk.until(desk.now + ms);
            phases.push(desk.phase());
        }
        desk.release_after(0, keys);
        desk.until(desk.now + 100);
        (phases, desk.phase())
    };
    let alone = phases(desk.clone(), AT_REST);
    let shown = DictationPhase::Recording {
        locked: false,
        shown: true,
    };
    assert_eq!((alone.0[2], alone.1), (shown, DictationPhase::Idle));
    for keys in [HELD, AT_REST] {
        let mut desk = desk.clone();
        desk.press_after(100, FIRST);
        assert_eq!(phases(desk, keys), alone, "{keys}");
    }
}

/// The transition of `settings` that `keys` have in the state `from`.
fn drawn(settings: &AppSettings, from: u32, on: On, keys: &str) -> Exit {
    let is_it =
        |exit: &Exit| exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys);
    let mut exits = exits(settings, KeyPlatform::Macos).into_iter();
    exits.find(is_it).expect("it is drawn")
}

/// The recording of [`FIRST`] shows and goes on with its press beside that key.
const GOES_ON: &str = "ctrl+f5";

/// `settings` with [`GOES_ON`] drawn beside [`FIRST`].
fn with_one_that_goes_on(settings: &AppSettings) -> AppSettings {
    let down = drawn(settings, REST, On::Press, FIRST).to;
    let held = drawn(settings, down, On::Time, FIRST).to;
    let press = exit(
        Target::Circle(down),
        On::Press,
        GOES_ON,
        Target::Circle(held),
    );
    let edits = vec![doing(press, &[Action::RevealRecording])];
    drawn_on_the_page(settings, DEFAULT_PROFILE_ID, edits, KeyPlatform::Macos)
}

/// While the last dictation is worked on a start waits, and a secret one is taken
/// back once another key makes its key a tap: what begins after the last
/// dictation is what that key's press asks for at rest, whichever of the two the
/// library says first. The keys are those at rest meanwhile (`KeysNow::at`): one
/// that is drawn beside the first key alone stays with the app in front.
#[test]
fn what_another_key_asks_for_while_the_first_waits_begins_after_the_last_dictation() {
    let (platform, library) = (KeyPlatform::Macos, LIBRARIES[0]);
    let settings = settings_but(&[HELD], platform, library);
    let down = drawn(&settings, REST, On::Press, FIRST).to;
    let beside = drawn(&settings, down, On::Press, AT_REST).id;
    let at_rest_alone = without_box(&settings, &beside, platform);
    let goes_on = with_one_that_goes_on(&settings);
    /// [`FIRST`] is a tap by the press of the other key.
    const OVERLAPS: [u64; 2] = [40, 40];
    /// It went up before that.
    const FOLLOWS: [u64; 2] = [40, 0];
    let begins = "pass start reveal stop: ctrl+f10";
    let at_once = "pass start stop: ctrl+f10";
    let (f8_typed, f5_typed) = ("pass: ctrl+f10 ctrl+f8", "pass: ctrl+f10 ctrl+f5");
    let cases = [
        ("to tap", &settings, TAPPED, OVERLAPS, at_once),
        ("to tap", &settings, TAPPED, FOLLOWS, at_once),
        ("to hold", &settings, AT_REST, OVERLAPS, begins),
        ("to hold", &settings, AT_REST, FOLLOWS, begins),
        ("at rest alone", &at_rest_alone, AT_REST, OVERLAPS, begins),
        ("at rest alone", &at_rest_alone, AT_REST, FOLLOWS, begins),
        ("beside alone", &settings, HELD, OVERLAPS, f8_typed),
        ("goes on", &goes_on, GOES_ON, OVERLAPS, f5_typed),
    ];
    let mut wrong = Vec::new();
    for (name, settings, keys, [after, up], expected) in cases {
        let mut desk = holding_back(settings);
        let at_rest = desk.keys();
        // The last dictation, worked on until the desk says that it is done.
        desk.busy = true;
        desk.press_after(100, AT_REST);
        desk.release_after(500, AT_REST);
        desk.until(desk.now + 100);
        assert_eq!(came(&mut desk), "start reveal stop: ", "{name}");
        desk.press_after(100, FIRST);
        match up {
            0 => {
                desk.release_after(after, FIRST);
                desk.press_after(0, keys);
            }
            up => {
                desk.press_after(after, keys);
                desk.release_after(up, FIRST);
            }
        }
        desk.until(desk.now + 40);
        desk.finish();
        desk.until(desk.now + 500);
        desk.release_after(0, keys);
        desk.until(desk.now + 100);
        if keys == TAPPED {
            // It runs on without its key.
            desk.press_after(0, END);
            desk.release_after(80, END);
            desk.until(desk.now + 100);
        }
        let found = came(&mut desk);
        desk.finish();
        let torn = desk.control.as_ref().map(|control| control.rules.torn);
        println!("{name}, {after} and {up} ms | {found} | torn {torn:?}");
        if found != expected || torn != Some(0) || desk.keys() != at_rest {
            wrong.push(format!(
                "{name}, {after} and {up} ms: {found} instead of {expected}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A key that is held by then is no tap: the start that waits with it stays. And
/// of two keys typed over each other none begins anything.
#[test]
fn a_start_that_waits_with_a_held_key_stays_and_two_typed_keys_begin_none() {
    let mut desk = holding_back(&settings(KeyPlatform::Macos, LIBRARIES[0]));
    desk.busy = true;
    desk.press_after(100, AT_REST);
    desk.release_after(500, AT_REST);
    desk.until(desk.now + 100);
    desk.did();
    let mut held = desk.clone();
    held.press_after(100, FIRST);
    held.press_after(HOLD_MS + 50, TAPPED);
    held.release_after(40, TAPPED);
    held.finish();
    assert!(held.records());
    held.release_after(500, FIRST);
    let stays = format!("start stop: {TAPPED}");
    assert_eq!(later(&mut held, 100), stays);
    for keys in [HELD, AT_REST] {
        let mut typed = desk.clone();
        typed.press_after(100, FIRST);
        typed.press_after(40, keys);
        typed.release_after(40, FIRST);
        typed.release_after(40, keys);
        typed.finish();
        typed.until(typed.now + 500);
        let did = typed.did();
        assert!(!did.iter().any(|did| did.starts_with("start")), "{did:?}");
        assert_eq!(typed.reached(), [FIRST, keys]);
    }
}

/// A transition beside the first key that goes on with its recording: the tap,
/// told right behind the press, doesn't end it, nor does the first key's real
/// release, which nobody tells. The next press and release of that key do, and so
/// does whatever else ends it, and then every key is as it was at rest.
#[test]
fn a_recording_another_key_goes_on_with_outlasts_the_tap() {
    type Ends = (&'static str, fn(&mut Desk), &'static str);
    let settings = with_one_that_goes_on(&settings(KeyPlatform::Macos, LIBRARIES[0]));
    let ends: [Ends; 3] = [
        ("the first key again", |desk| desk.tap(FIRST), "stop: "),
        ("an end key", |desk| desk.tap(END), "stop: "),
        ("Escape", Desk::escape, "cancel the recording: "),
    ];
    for (name, ends, comes) in ends {
        let mut desk = holding_back(&settings);
        let at_rest = desk.keys();
        desk.press_after(100, FIRST);
        assert!(desk.hears(GOES_ON).is_some(), "its transition runs");
        desk.press_after(40, GOES_ON);
        assert_eq!(came(&mut desk), "start reveal pass: ctrl+f10 …", "{name}");
        desk.release_after(40, GOES_ON);
        desk.release_after(40, FIRST);
        assert_eq!(later(&mut desk, 5_000), ":  …", "{name}");
        ends(&mut desk);
        assert_eq!(later(&mut desk, 500), comes, "{name}");
        assert_eq!(desk.keys(), at_rest, "{name}");
        assert_eq!(first_for(&mut desk, 80), DROPS, "{name}");
    }
}

/// An update's install holds starts off: the second key's is told once that key is
/// a hold, though the first one was a tap only after its press. A typed one never is.
#[test]
fn a_start_held_off_over_a_typed_key_is_told_once_it_is_a_hold() {
    let settings = settings(KeyPlatform::Macos, LIBRARIES[0]);
    let told = |desk: &Desk| -> Vec<String> {
        let words = desk.shared.app().told.words.clone().into_iter();
        let held = words.filter_map(|(_, word)| match word {
            told::Word::StartHeld(binding) => Some(binding),
            _ => None,
        });
        held.collect()
    };
    let both_down = || {
        let mut desk = holding_back(&settings);
        desk.board.hold_starts_if_idle();
        desk.press_after(100, FIRST);
        desk.press_after(60, AT_REST);
        assert!(told(&desk).is_empty());
        desk
    };
    let mut held = both_down();
    held.until(held.now + HOLD_MS + 1);
    assert_eq!(told(&held), ["hold_key:at_rest"]);
    let mut typed = both_down();
    typed.release_after(60, AT_REST);
    typed.until(typed.now + 1_000);
    assert!(told(&typed).is_empty());
}

/// Another application comes to the front while the first key is held back. That
/// key's state is still its workflow's, so a second key the other profile doesn't
/// know begins what is drawn there and ends it, and then the other profile applies.
#[test]
fn a_second_start_after_the_application_in_front_changed_ends_as_drawn() {
    let (platform, library) = (KeyPlatform::Macos, LIBRARIES[0]);
    let settings = the_user_s_and_the_factory_s(factory(platform, library), platform);
    let mut desk = holding_back(&settings);
    desk.profile(Some(WORK));
    let at_work = desk.keys();
    desk.profile(None);
    assert_ne!(desk.keys(), at_work);
    desk.press_after(100, "ctrl+return");
    desk.until(desk.now + 40);
    desk.profile(Some(WORK));
    desk.press_after(60, "shift+space");
    assert_eq!(came(&mut desk), "start discard pass start: ctrl+return …");
    assert_eq!(later(&mut desk, 400), "reveal:  …");
    desk.release_after(40, "ctrl+return");
    desk.release_after(40, "shift+space");
    assert_eq!(later(&mut desk, 500), "stop: ");
    assert_eq!(desk.keys(), at_work);
}

#[path = "two_starts_by_hand_tests.rs"]
mod by_hand;
