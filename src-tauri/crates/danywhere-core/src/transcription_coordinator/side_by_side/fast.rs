//! Fast hands, another app in front, and a key that is still down: the rules a
//! dictation follows there, each with the cases at its edges and those that
//! went wrong once.

use std::sync::{Arc, OnceLock};

use super::came::{all_come, keyboards, taken, Case};
use super::sequences::keys_in;
use super::{setups, Setup};
use crate::append_text::KeyPlatform::{Linux, Macos, Windows};
use crate::settings::KeyboardImplementation::{HandyKeys, Tauri};

/// The factory's keys on each system, with our library and with the system's
/// shortcuts, which report a key held as pressed again and again on Linux.
fn factory() -> &'static [Arc<Setup>; 3] {
    static MADE: OnceLock<[Arc<Setup>; 3]> = OnceLock::new();
    MADE.get_or_init(|| {
        [(Macos, HandyKeys), (Windows, Tauri), (Linux, Tauri)]
            .map(|(platform, library)| setups::as_new(platform, library))
    })
}

/// The hold time is 300 ms: let go of before, a key was tapped and the
/// recording runs on; after, its release ends what it began.
#[test]
fn a_key_is_tapped_before_the_hold_time_and_held_after_it() {
    const CASES: [Case; 4] = [
        (
            "just before",
            "0 press $key, 290 release $key, 1000 tap $ends, 1500 finished",
            "0 text 1000",
        ),
        (
            "just after",
            "0 press $key, 310 release $key, 1500 finished",
            "0 text 310",
        ),
        (
            "the instruction's key just before",
            "0 tap $key, 500 press $spoken, 790 release $spoken, 2000 tap $ends, 2500 finished",
            "0 instruction 2000",
        ),
        (
            "the instruction's key just after",
            "0 tap $key, 500 press $spoken, 810 release $spoken, 2500 finished",
            "0 instruction 810",
        ),
    ];
    all_come(factory(), &CASES);
}

/// A key that bounces, or is gone for less than the 50 ms a release waits, was
/// pressed once (#808).
#[test]
fn a_key_that_bounces_counts_once() {
    const CASES: [Case; 6] = [
        ("at its press", "0 press $key, 5 release $key, 10 press $key, 1000 release $key, 1500 finished", "0 text 1000"),
        ("at the release of a tap", "0 press $key, 100 release $key, 105 press $key, 110 release $key, 1000 tap $ends, 1500 finished", "0 text 1000"),
        ("at the release of a hold", "0 press $key, 500 release $key, 505 press $key, 510 release $key, 1500 finished", "0 text 510"),
        ("at the end key's press", "0 tap $key, 1000 press $ends, 1005 release $ends, 1010 press $ends, 1100 release $ends, 1500 finished", "0 text 1000"),
        ("at the end key's release", "0 tap $key, 1000 press $ends, 1100 release $ends, 1105 press $ends, 1110 release $ends, 1500 finished", "0 text 1000"),
        ("gone for 40 ms while it holds", "0 press $key, 1000 release $key, 1040 press $key, 2000 release $key, 2500 finished", "0 text 2000"),
    ];
    all_come(factory(), &CASES);
}

/// However soon the next key comes, it counts as if it came slowly (#816).
#[test]
fn a_key_pressed_soon_after_another_counts() {
    const CASES: [Case; 3] = [
        ("the end 40 ms after a tap", "0 press $key, 30 release $key, 70 press $ends, 100 release $ends, 1500 finished", "0 text 70"),
        ("a tap 60 ms after a held dictation waits for it", "0 press $key, 500 release $key, 560 press $key, 590 release $key, 1500 finished", "0 text 500, 1500 text runs"),
        ("the instruction's key 5 ms after the start key went up", "0 press $key, 100 release $key, 105 press $spoken, 135 release $spoken, 1000 tap $ends, 1500 finished", "0 instruction 1000"),
    ];
    all_come(factory(), &CASES);
    // On Linux both are on Space, which goes down once.
    const BOTH_DOWN: [Case; 2] = [
        ("both down, the start key up first", "0 press $key, 40 press $spoken, 80 release $key, 120 release $spoken, 1500 tap $ends, 2000 finished", "0 instruction 1500"),
        ("both down, the instruction's up first", "0 press $key, 40 press $spoken, 80 release $spoken, 120 release $key, 1500 tap $ends, 2000 finished", "0 instruction 1500"),
    ];
    all_come(&factory()[..2], &BOTH_DOWN);
}

/// Each recording is asked for by a press of its own: a key still down that is
/// reported with a modifier less, or again and again, begins none (#803), and a
/// start that waits is taken back by its key.
#[test]
fn no_recording_begins_without_a_press_of_its_own() {
    // ⌥Space switches into a state where Space alone starts.
    let example = [
        setups::option_and_space(Macos, HandyKeys),
        setups::option_and_space(Windows, Tauri),
    ];
    const HELD: [Case; 2] = [
        ("Option goes up first", "0 press alt+space, 100 press space, 700 release space, 1500 tap space, 2000 finished", "1500 text runs"),
        ("and Space is reported again and again", "0 press alt+space, 100 press space, 200 press space, 300 press space, 500 release space, 2500 tap space, 3000 finished", "2500 text runs"),
    ];
    all_come(&example, &HELD);
    const WAITS: [Case; 2] = [
        ("asked for and taken back", "0 tap $key, 1000 tap $ends, 1200 tap $key, 1500 tap $key, 2000 finished", "0 text 1000"),
        ("asked for once more after that", "0 tap $key, 1000 tap $ends, 1200 tap $key, 1500 tap $key, 1800 tap $key, 2500 finished", "0 text 1000, 2500 text runs"),
    ];
    all_come(factory(), &WAITS);
}

/// The keys of the app in front apply at once, and the dictation goes on: the
/// key that holds it still ends it, and so does an end key of the profile there.
#[test]
fn a_dictation_goes_on_with_the_keys_of_the_app_in_front() {
    const CASES: [Case; 7] = [
        ("the held key is known there", "0 press $key, 500 profile other end, 1000 release $key, 1500 finished", "0 text 1000"),
        ("the held key is unknown there", "0 press $key, 500 profile other keys, 1000 release $key, 1500 finished", "0 text 1000"),
        ("there and back while a key holds", "0 press $key, 400 profile other keys, 460 profile defaults, 1000 release $key, 1500 finished", "0 text 1000"),
        ("tapped, its end key", "0 tap $key, 500 profile other end, 1000 tap $end, 1500 finished", "0 text 1000"),
        ("tapped, its only key", "0 tap $key, 500 profile other keys, 1000 tap $other, 1500 finished", "0 text 1000"),
        ("a start that waits", "0 tap $key, 1000 tap $ends, 1200 tap $key, 1400 profile other keys, 2000 finished", "0 text 1000, 2000 text runs"),
        ("right after a dictation", "0 press $key, 500 release $key, 520 profile other keys, 1000 finished, 1500 tap $other, 2000 tap $other, 2500 finished", "0 text 520, 1500 text 2000"),
    ];
    all_come(factory(), &CASES);
}

/// The key that ended a dictation is still down: a start key counts beside it
/// all the same (#840, #816).
#[test]
fn a_start_key_counts_while_the_key_that_ended_is_down() {
    const CASES: [Case; 3] = [
        ("while the last one is worked on", "0 tap ctrl+f1, 1000 press shift+f2, 1100 tap ctrl+f1, 1300 release shift+f2, 2000 finished", "0 text 1000, 2000 text runs"),
        ("once it is worked through", "0 tap ctrl+f1, 1000 press shift+f2, 1100 finished, 1200 tap ctrl+f1, 1500 release shift+f2", "0 text 1000, 1200 text runs"),
        ("a held key whose recording a command ended", "0 press f2, 700 command toggle, 1000 tap ctrl+f1, 1500 release f2, 2000 finished", "0 text 700, 2000 text runs"),
    ];
    all_come(keyboards(), &CASES);
    const ELSEWHERE: [Case; 1] = [(
        "another app's start key",
        "0 tap $key, 1000 press $ends, 1050 profile other keys, 1200 tap $other, 1500 release $ends, 2000 finished",
        "0 text 1000, 2000 text runs",
    )];
    all_come(factory(), &ELSEWHERE);
}

/// While a start waits, no other key but its own takes it back.
#[test]
fn a_start_that_waits_stays_whatever_other_key_is_pressed() {
    const CASES: [Case; 3] = [
        ("the instruction's key", "0 press f2, 700 release f2, 1000 tap ctrl+f1, 1400 tap f3, 2000 finished", "0 text 700, 2000 text runs"),
        ("an end key", "0 press f2, 700 release f2, 1000 tap ctrl+f1, 1400 tap shift+f2, 2000 finished", "0 text 700, 2000 text runs"),
        ("a hold key", "0 press f2, 700 release f2, 1000 tap ctrl+f1, 1400 press f2, 1900 release f2, 2500 finished", "0 text 700, 2500 text runs"),
    ];
    all_come(keyboards(), &CASES);
}

/// Escape drops what is recorded and asked for, and the next press begins anew,
/// though the key that held the recording is let go of only then.
#[test]
fn after_escape_the_next_press_begins_a_dictation() {
    const CASES: [Case; 4] = [
        ("with the key held", "0 press f2, 500 escape, 900 release f2, 1500 press f2, 2200 release f2, 3000 finished", "0 cancelled 500, 1500 text 2200"),
        ("in the instruction", "0 tap ctrl+f1, 500 tap f3, 1000 escape, 1500 tap ctrl+f1, 2000 tap shift+f1, 2500 finished", "0 cancelled 1000, 1500 text 2000"),
        ("right after a tap", "0 press ctrl+f1, 100 release ctrl+f1, 120 escape, 160 press ctrl+f1, 190 release ctrl+f1, 1500 tap shift+f2, 2000 finished", "0 cancelled 120, 160 text 1500"),
        ("the cross while a start waits", "0 press f2, 700 release f2, 1000 tap ctrl+f1, 1200 cancel, 2000 finished, 2500 tap ctrl+f1, 3000 tap shift+f2, 3500 finished", "0 text 700, 2500 text 3000"),
    ];
    all_come(keyboards(), &CASES);
}

/// During a recording the app in front loses no key nobody drew, whatever began
/// it (#799).
#[test]
fn a_recording_takes_only_keys_that_are_drawn() {
    for setup in keyboards() {
        let mut drawn = keys_in(setup);
        drawn.push("escape".to_string());
        for words in [
            "0 press f2",
            "0 tap ctrl+f1",
            "0 command toggle",
            "0 tap ctrl+f1, 500 press f3",
        ] {
            let taken = taken(setup, words);
            let foreign: Vec<_> = taken.iter().filter(|one| !drawn.contains(one)).collect();
            assert!(foreign.is_empty(), "{}, {words}: {foreign:?}", setup.name);
            assert!(!taken.is_empty(), "{}, {words}: an end key", setup.name);
        }
    }
}
