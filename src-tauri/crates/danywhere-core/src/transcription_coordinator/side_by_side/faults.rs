//! Faults the new flow had, each by its shortest sequence: what today's flow
//! does with it is asked of the new one. None of them is meant, so none has a
//! number in [`super::meant`]; one that isn't put right yet is ignored.

use std::sync::Arc;

use super::super::workflow_states::{doing, edited, exit, REST_};
use super::files::by_hand_on;
use super::new::New;
use super::play::{played, Moment};
use super::proof::computers;
use super::sequences::sequence;
use super::setups::setup;
use super::today::Today;
use super::{Recorded, Seen, Setup};
use crate::append_text::KeyPlatform::{self, Macos};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::KeyboardImplementation::{self, HandyKeys};
use crate::workflow::edit::Target;
use crate::workflow::{Action, Exit, On, OTHER_KEY, REST};

/// The user's keys, and with ⌃G drawn on the page to start and to end beside
/// them: a "tap", which does both as it goes up.
const KEYS: &str = "byHand.json large, after change 4";
const TAPPED: &str = "byHand.json large, after change 6";

/// The user's keys with ⌃G beside them, which starts and ends as it goes down
/// in the first and as it goes up in the second.
fn with_g(platform: KeyPlatform, library: KeyboardImplementation) -> [Arc<Setup>; 2] {
    const G: &str = "ctrl+g";
    let both = by_hand_on(platform, library, |one| [KEYS, TAPPED].contains(&one));
    let [keys, tapped]: [Arc<Setup>; 2] = both.try_into().ok().expect("both are recorded");
    let [starts, records, ends] = [1, 2, 3].map(Target::New);
    let end = [
        Action::StopRecording,
        Action::Recognize,
        Action::PostProcess,
        Action::History,
        Action::Insert,
    ];
    let edits = vec![
        doing(exit(REST_, On::Press, G, starts), &[Action::StartRecording]),
        exit(starts, On::Release, G, records),
        doing(exit(records, On::Press, G, ends), &end),
        exit(ends, On::Release, G, REST_),
    ];
    let settings = edited(&keys.settings, DEFAULT_PROFILE_ID, edits, platform);
    let pressed = setup(
        "the user's keys, and G pressed",
        platform,
        library,
        settings,
    );
    [pressed, tapped]
}

/// The moments of the events at which a recording that shows begins.
fn begins(moments: &[Moment]) -> Vec<usize> {
    let shows = |seen: &Seen| *seen == Seen::Begins(Recorded::Text);
    let begun = moments.iter().filter(|one| one.seen.iter().any(shows));
    begun.map(|one| one.event).collect()
}

/// macOS with our library: ⌃Return is held back and records secretly, and ⌃G,
/// a start key drawn at rest, goes down before the hold time is over. ⌃Return
/// is then a tap and goes to the app in front, and ⌃G begins a dictation. So it
/// does while somebody types.
#[test]
fn a_start_key_pressed_while_another_is_held_back_begins_its_dictation() {
    let [setup, _] = &with_g(Macos, HandyKeys);
    for held in ["ctrl+return", "return", "space", "a"] {
        let words = format!(
            "0 press {held}, 90 press ctrl+g, 150 release ctrl+g, 200 release {held}, \
             1000 press ctrl+g, 1060 release ctrl+g"
        );
        let sequence = sequence(setup, "", &words);
        assert_eq!(begins(&played::<Today>(&sequence)), [1], "today: {words}");
        assert_eq!(begins(&played::<New>(&sequence)), [1], "new: {words}");
    }
}

/// The same where ⌃G begins as it goes up, whichever of the two goes up first.
#[test]
fn a_start_key_let_go_of_while_another_is_held_back_begins_its_dictation() {
    let [_, setup] = &with_g(Macos, HandyKeys);
    for held in ["ctrl+return", "return", "space", "a"] {
        for (first, then, begun) in [("ctrl+g", held, 2), (held, "ctrl+g", 3)] {
            let words =
                format!("0 press {held}, 90 press ctrl+g, 150 release {first}, 200 release {then}");
            let sequence = sequence(setup, "", &words);
            assert_eq!(
                begins(&played::<Today>(&sequence)),
                [begun],
                "today: {words}"
            );
            assert_eq!(begins(&played::<New>(&sequence)), [begun], "new: {words}");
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
        for setup in with_g(platform, library) {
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
