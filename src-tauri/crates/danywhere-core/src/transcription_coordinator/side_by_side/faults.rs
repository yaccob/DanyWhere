//! Faults the new flow had, each by its shortest sequence: what today's flow
//! does with it is asked of the new one. None of them is meant, so none has a
//! number in [`super::meant`]; one that isn't put right yet is ignored.

use std::sync::Arc;

use super::files::by_hand_on;
use super::new::New;
use super::play::{played, Moment};
use super::proof::computers;
use super::sequences::sequence;
use super::setups::{and_another_start, users};
use super::today::Today;
use super::{Recorded, Seen, Setup};
use crate::append_text::KeyPlatform;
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
