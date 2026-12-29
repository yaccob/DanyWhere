//! Faults the new flow had, each by its shortest sequence: what today's flow
//! does with it is asked of the new one. None of them is meant, so none has a
//! number in [`super::meant`]; one that isn't put right yet is ignored.

use std::sync::Arc;

use super::files::by_hand_on;
use super::lost::came_of;
use super::new::New;
use super::play::{played, Moment};
use super::proof::computers;
use super::sequences::sequence;
use super::setups::{and_another_start, users};
use super::today::Today;
use super::{setups, Recorded, Seen, Setup};
use crate::append_text::KeyPlatform::{self, Macos};
use crate::settings::KeyboardImplementation::HandyKeys;
use crate::workflow::{Action, Exit, On, OTHER_KEY, REST};

/// The user's keys, and ⌃G drawn to start beside them.
const DRAWN: &str = "byHand.json large, after change 5";

/// The moments of the events at which a recording that shows begins.
fn begins(moments: &[Moment]) -> Vec<usize> {
    let shows = |seen: &Seen| *seen == Seen::Begins(Recorded::Text);
    let begun = moments.iter().filter(|one| one.seen.iter().any(shows));
    begun.map(|one| one.event).collect()
}

/// The events at which a recording begins that shows, by today's flow and by
/// the new one, with `held` down and ⌃G pressed 90 ms later and once more much
/// later.
fn begun_by_another_start(setup: &Arc<Setup>, held: &str) -> [Vec<usize>; 2] {
    let words = format!(
        "0 press {held}, 90 press ctrl+g, 150 release ctrl+g, 200 release {held}, \
         1000 press ctrl+g, 1060 release ctrl+g"
    );
    let sequence = sequence(setup, "", &words);
    [
        begins(&played::<Today>(&sequence)),
        begins(&played::<New>(&sequence)),
    ]
}

/// macOS with our library: ⌃Return, Return or Space is held back and records
/// secretly, and ⌃G, a start key drawn at rest, goes down before the hold time
/// is over. The first key is then a tap and goes to the app in front, and ⌃G
/// begins a dictation. So it does while somebody types.
#[test]
fn a_start_key_pressed_while_another_is_held_back_begins_its_dictation() {
    let setup = &and_another_start(&users(KeyPlatform::Macos, HandyKeys));
    for held in ["ctrl+return", "return", "space", "a"] {
        let [today, new] = begun_by_another_start(setup, held);
        assert_eq!(today, [1], "today: {held}");
        assert_eq!(new, [1], "new: {held}");
    }
}

/// The same everywhere else, and with a letter still down, which is registered
/// nowhere and so known to nobody: no start is lost.
#[test]
fn a_start_key_pressed_while_no_other_is_held_back_begins_as_today() {
    for (platform, library) in computers() {
        let setup = &and_another_start(&users(platform, library));
        let holds_back = (platform, library) == (KeyPlatform::Macos, HandyKeys);
        for held in ["ctrl+return", "return", "space", "v"] {
            if holds_back && held != "v" {
                continue;
            }
            let [today, new] = begun_by_another_start(setup, held);
            assert!(!today.is_empty());
            assert_eq!(new, today, "{held} on {platform:?} with {library:?}");
            eprintln!("{held} on {platform:?} with {library:?}: {today:?}");
        }
    }
}

/// Whichever key that records secretly is down, or a letter, and whichever has a
/// box at rest: on every computer it begins the dictations it begins today.
#[test]
fn every_start_key_begins_its_dictation_while_another_key_is_down_as_today() {
    let is_other = |exit: &&Exit| exit.keys.as_deref() == Some(OTHER_KEY);
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    let mut otherwise = Vec::new();
    let mut count = 0;
    for (platform, library) in computers() {
        for setup in by_hand_on(platform, library, |one| one == DRAWN) {
            let kept = setup.app.clone().kept();
            let at_rest = kept.made.workflow.exits_from(REST);
            let presses = at_rest.filter(|exit| exit.on == On::Press);
            let presses: Vec<_> = presses.filter(|exit| !is_other(exit)).collect();
            let keys = |exit: &Exit| exit.keys.clone().unwrap_or_default();
            let secret = |exit: &&&Exit| {
                let mut steps = exit.steps.iter();
                steps.any(|step| step.action == Action::StartSecret)
            };
            let held = presses.iter().filter(secret).map(|exit| keys(exit));
            let starts: Vec<String> = presses.iter().map(|exit| keys(exit)).collect();
            for held in held.chain(["a".to_string()]) {
                for start in starts.iter().filter(|start| main(start) != main(&held)) {
                    let words = format!(
                        "0 press {held}, 90 press {start}, 150 release {start}, 200 release {held}"
                    );
                    let sequence = sequence(&setup, "", &words);
                    let today = begins(&played::<Today>(&sequence));
                    let new = begins(&played::<New>(&sequence));
                    count += 1;
                    if today != new {
                        let name = &setup.name;
                        otherwise.push(format!("{name}: {words}: today {today:?}, new {new:?}"));
                    }
                }
            }
        }
    }
    eprintln!("{count} sequences, {} otherwise", otherwise.len());
    let told = otherwise.join("\n");
    assert!(
        otherwise.is_empty(),
        "{} of {count}\n{told}",
        otherwise.len()
    );
}

/// The user's keys with a state ⌥Space switches to, and with ⌃G drawn to start
/// in the place of ⌃Space, on macOS with our library: what each of these does is
/// what it does today, dictation by dictation and in the state it ends in.
fn does_as_today(words: &[&str]) {
    let users = setups::and_a_state(&setups::users(Macos, HandyKeys));
    let drawn = by_hand_on(Macos, HandyKeys, |one| one == DRAWN).remove(0);
    let on_each = |words: &&str| {
        let with_a_letter = words.replace("ctrl+space", "ctrl+g");
        [(&users, words.to_string()), (&drawn, with_a_letter)]
    };
    for (setup, words) in words.iter().flat_map(on_each) {
        let sequence = sequence(setup, "", &words);
        let came = |moments: Vec<Moment>| {
            let state = moments.last().and_then(|last| last.stands.state.clone());
            (came_of(&sequence.events, &moments), state)
        };
        let (today, new) = (played::<Today>(&sequence), played::<New>(&sequence));
        assert_eq!(came(new), came(today), "new, today: {words}");
    }
}

#[test]
fn a_start_or_a_hold_key_pressed_while_a_hold_key_is_held_back_begins_as_today() {
    does_as_today(&[
        "0 press return, 90 press ctrl+space, 150 release ctrl+space, 200 release return, 1000 press shift+return, 1060 release shift+return, 2000 finished",
        "0 press return, 90 press space, 200 release return, 800 release space, 2000 finished",
    ]);
}

#[test]
fn the_key_that_switches_does_so_while_a_hold_key_is_held_back_as_today() {
    does_as_today(&[
        "0 press return, 90 press alt+space, 150 release alt+space, 200 release return, 1000 press ctrl+space, 1060 release ctrl+space, 2000 press shift+return, 2060 release shift+return, 3000 finished",
    ]);
}

#[test]
fn one_hold_key_after_another_ends_as_today() {
    does_as_today(&[
        "0 press space, 90 press return, 150 release space, 610 press space, 1070 release space, 1130 release return, 2000 finished, 3000 finished",
        "0 press space, 90 press return, 150 release space, 610 press space, 1070 release return, 1130 release space, 2000 finished, 3000 finished",
        "0 press space, 90 press return, 150 release space, 610 press space, 2000 finished, 3000 finished",
    ]);
}

/// Between the two starts another hold key is tapped, or the instruction's.
#[test]
fn an_instruction_after_a_tapped_start_and_hold_keys_ends_as_today() {
    does_as_today(&[
        "0 press return, 90 press ctrl+space, 150 release ctrl+space, 210 press ctrl+return, 270 release ctrl+return, 330 press ctrl+space, 390 press ctrl+tab, 850 release ctrl+tab, 910 release ctrl+space, 2000 finished",
        "0 press return, 90 press ctrl+space, 150 release ctrl+space, 210 press tab, 270 release tab, 330 press ctrl+space, 390 press ctrl+tab, 850 release ctrl+tab, 910 release ctrl+space, 2000 finished",
        "0 press return, 90 press ctrl+space, 150 release ctrl+space, 210 press shift+space, 270 release shift+space, 330 press ctrl+space, 390 press ctrl+tab, 850 release ctrl+tab, 910 release ctrl+space, 2000 finished",
    ]);
}

/// Wherever a box for any other key leads, and whatever a start key would do
/// behind it: it begins and ends the dictations it does today, on every computer.
/// So one that ends a recording that shows begins none, which would run on with
/// that key long up. When one that was only a tap is dropped is no matter: today
/// that may be once its key goes up.
#[test]
fn a_start_key_pressed_as_any_other_key_does_what_it_does_today() {
    let mut otherwise = Vec::new();
    for (platform, library) in computers() {
        for (first, setup) in &setups::with_another_key(platform, library) {
            for words in [
                "0 press FIRST, 60 press ctrl+g, 120 release ctrl+g, 180 release FIRST",
                "0 press FIRST, 60 release FIRST, 120 press ctrl+g, 180 release ctrl+g",
                "0 press FIRST, 500 press ctrl+g, 560 release ctrl+g, 620 release FIRST",
            ] {
                let words = words.replace("FIRST", first);
                let words = format!(
                    "{words}, 1000 finished, 2000 press ctrl+g, 2060 release ctrl+g, 3000 finished"
                );
                let sequence = sequence(setup, "", &words);
                let came = |moments: Vec<Moment>| {
                    let last = moments.last().map(|last| &last.stands);
                    let last = last.map(|last| (last.records, last.microphone, last.state.clone()));
                    let came = came_of(&sequence.events, &moments).into_iter();
                    let kept = came.filter(|(_, over)| over.is_none_or(|(_, how)| how == "ends"));
                    (kept.collect::<Vec<_>>(), last)
                };
                let today = came(played::<Today>(&sequence));
                let new = came(played::<New>(&sequence));
                if new != today {
                    let name = &setup.name;
                    otherwise.push(format!(
                        "{name}: {words}\n  today {today:?}\n  new   {new:?}"
                    ));
                }
            }
        }
    }
    let told = otherwise.join("\n");
    assert!(
        otherwise.is_empty(),
        "{} otherwise\n{told}",
        otherwise.len()
    );
}
