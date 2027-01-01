//! A second start a person draws beside a key that records already, transition
//! by transition as the page changes a workflow (`page::edit`): what was recorded
//! is dropped and a new recording begins, which its own key ends. Beside a
//! recording that begins secretly and beside one that shows, on every system with
//! every keyboard library. On Linux a recording registers no key that isn't one at
//! rest: there the second key is one at rest too.

use serde_json::{json, Value};

use super::*;
use crate::profile_layers::Scope;
use crate::workflow::page::{self, EditableExit};
use crate::workflow::runnable::Lacks;
use crate::workflow::view::{view_by, END_NOT_ON_LINUX};
use crate::workflow::Need;

/// The key a person draws the second start on.
const SECOND: &str = "ctrl+f9";
/// A recording that shows and lasts as long as its key is down.
const HELD_DOWN: DictationPhase = DictationPhase::Recording {
    locked: false,
    shown: true,
};

/// A keyboard at one of the systems, with the workflow drawn on it so far.
struct Page {
    platform: KeyPlatform,
    library: KeyboardImplementation,
    name: String,
    settings: AppSettings,
}

impl Page {
    /// The lists' workflow: `holds` holds a recording, [`TAPPED`] starts one that
    /// shows, and so does [`SECOND`] at rest where it is `at_rest` too.
    fn of(
        (platform, library): (KeyPlatform, KeyboardImplementation),
        holds: &str,
        at_rest: bool,
    ) -> Self {
        let mut lists = stored_on(platform, library);
        lists.start_keys = vec![start("tapped", TAPPED)];
        if at_rest {
            lists.start_keys.push(start("second", SECOND));
        }
        lists.hold_keys = vec![end("first", holds)];
        lists.end_keys = vec![end("end", END)];
        if platform == KeyPlatform::Linux {
            // Only a key at rest ends a recording there.
            lists.end_keys = vec![end("end", TAPPED), end("second", SECOND)];
        }
        Self::made_of(lists, platform, library)
    }

    /// A lists' workflow in which a tap starts every recording.
    fn without_a_held_key((platform, library): (KeyPlatform, KeyboardImplementation)) -> Self {
        let mut lists = stored_on(platform, library);
        lists.start_keys = vec![start("tapped", TAPPED)];
        lists.hold_keys = Vec::new();
        lists.end_keys = vec![end("end", TAPPED)];
        Self::made_of(lists, platform, library)
    }

    fn made_of(lists: AppSettings, platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        Self {
            platform,
            library,
            name: format!("{} with {}", system_name(platform), library_name(library)),
            settings: settled(lists, platform),
        }
    }

    fn drawn(&self) -> Vec<EditableExit> {
        let editing = page::editing(&self.settings, &Scope::Defaults, self.platform);
        editing.expect("the page's workflow").exits
    }

    fn there(&self, from: u32, on: &str, keys: &str) -> Option<EditableExit> {
        let is_it = |exit: &EditableExit| {
            exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys)
        };
        self.drawn().into_iter().find(is_it)
    }

    /// The state the press of `keys` at rest leads to.
    fn down(&self, keys: &str) -> u32 {
        let press = self.there(REST, "press", keys);
        press.expect("it is one at rest").to
    }

    fn changes(&mut self, change: Value) {
        let done = page::edit(&mut self.settings, &Scope::Defaults, &change, self.platform);
        done.unwrap_or_else(|code| panic!("{}: {change}: {code}", self.name));
        stored::settle(&mut self.settings, self.platform, None);
    }

    /// Draws the transition out of `from` on `on` of [`SECOND`] into `to`, tied to
    /// no other, in the place of the lists' own there: its id and its state.
    fn draws(&mut self, from: u32, on: &str, to: Value, steps: &[&str]) -> (String, u32) {
        if let Some(there) = self.there(from, on, SECOND) {
            self.changes(json!({ "op": "remove_exit", "exit": there.id }));
        }
        let steps: Vec<Value> = steps.iter().map(|step| does(step)).collect();
        self.changes(json!({
            "op": "add_exit", "from": { "circle": from }, "on": on, "keys": SECOND,
            "to": to, "steps": steps, "like": null,
        }));
        let drawn = self.there(from, on, SECOND).expect("it is drawn");
        (drawn.id, drawn.to)
    }

    /// Draws both: [`SECOND`] down in `from` does `steps`, and up it ends what
    /// began with the text. With what the first lacked before the second was there.
    fn draws_both(&mut self, from: u32, steps: &[&str]) -> Vec<Lacks> {
        let (begins, there) = self.draws(from, "press", json!({ "new": 0 }), steps);
        let lacked = self.lacks(&begins);
        let ends = ["stop_recording", "recognize", "history", "insert"];
        self.draws(there, "release", json!({ "circle": REST }), &ends);
        lacked
    }

    /// What the picture says the transition `id` lacks.
    fn lacks(&self, id: &str) -> Vec<Lacks> {
        let view = view_by(&self.settings, &Scope::Defaults, self.platform, false, true);
        let not_running = view.expect("the picture").not_running.into_iter();
        let its = not_running.filter(|one| one.id == id);
        its.flat_map(|one| one.lacks).collect()
    }

    /// What those drawn on [`SECOND`] out of `from` lack.
    fn lacking(&self, from: u32) -> Vec<Lacks> {
        let begins = self.there(from, "press", SECOND).expect("it is drawn");
        let ends = self.there(begins.to, "release", SECOND);
        let ends = ends.expect("it is drawn");
        [self.lacks(&begins.id), self.lacks(&ends.id)].concat()
    }

    fn desk(&self) -> Desk {
        let mut desk = Desk::new(&self.settings, self.platform, self.library).by_rules();
        desk.tells_passes = true;
        desk
    }
}

/// `step` as the page hands it over; the key handed on is the one held back.
fn does(step: &str) -> Value {
    match step.split_once(' ') {
        Some((does, key)) => json!({ "do": does, "key": key }),
        None => json!({ "do": step }),
    }
}

fn machines() -> impl Iterator<Item = (KeyPlatform, KeyboardImplementation)> {
    let systems = SYSTEMS.into_iter();
    systems.flat_map(|platform| LIBRARIES.map(|library| (platform, library)))
}

/// Which keys hold the first recording: ⌃F10, and the space bar where it can be a
/// key at rest.
fn holding((platform, library): (KeyPlatform, KeyboardImplementation)) -> Vec<&'static str> {
    match (platform, library) {
        (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) => vec![FIRST, "space"],
        _ => vec![FIRST],
    }
}

/// [`SECOND`] down beside a key that records secretly: held until the person has
/// spoken, it brings the text as it goes up, whichever of the two goes up first.
#[test]
fn a_second_start_drawn_beside_a_held_key_brings_its_text() {
    for machine in machines() {
        for holds in holding(machine) {
            let mut page = Page::of(machine, holds, machine.0 == KeyPlatform::Linux);
            let name = format!("{}, {holds}", page.name);
            let down = page.down(holds);
            let passes = format!("pass_key {holds}");
            let lacked = page.draws_both(down, &["discard_recording", &passes, "start_recording"]);
            // What is missing as long as nothing ends it.
            let end_missing = |lacks: &Lacks| matches!(lacks, Lacks::EndOfRecording { .. });
            assert!(lacked.iter().any(end_missing), "{name}: {lacked:?}");
            assert_eq!(page.lacking(down), [], "{name}");
            // The settings read again are those stored.
            let file = serde_json::to_value(&page.settings).unwrap();
            let mut read: AppSettings = serde_json::from_value(file.clone()).unwrap();
            stored::settle(&mut read, page.platform, None);
            assert_eq!(serde_json::to_value(&read).unwrap(), file, "{name}");

            let desk = page.desk();
            let at_rest = desk.keys();
            let held_back = machine == (KeyPlatform::Macos, LIBRARIES[0]);
            let begins = match held_back {
                true => format!("start discard pass start: {holds} …"),
                false => "start discard start:  …".to_string(),
            };
            for first_goes_up_first in [false, true] {
                let mut desk = desk.clone();
                desk.press_after(100, holds);
                desk.press_after(40, SECOND);
                assert_eq!(came(&mut desk), begins, "{name}");
                if first_goes_up_first {
                    desk.release_after(40, holds);
                }
                assert_eq!(later(&mut desk, 2_000), ":  …", "{name}: spoken");
                assert_eq!(desk.phase(), HELD_DOWN, "{name}");
                desk.release_after(0, SECOND);
                assert_eq!(later(&mut desk, 100), "stop: ", "{name}");
                if !first_goes_up_first {
                    desk.release_after(40, holds);
                }
                assert_eq!(later(&mut desk, 500), NOTHING, "{name}");
                assert_eq!((desk.circle(), desk.keys()), (REST, at_rest.clone()));
                assert_eq!(desk.differed(), 0, "{name}");
            }
        }
    }
}

/// The same in a recording that shows and runs on without its key.
#[test]
fn a_second_start_drawn_in_a_recording_that_shows_brings_its_text() {
    for machine in machines() {
        let mut page = Page::of(machine, FIRST, machine.0 == KeyPlatform::Linux);
        let name = page.name.clone();
        let runs = page.down(TAPPED);
        page.draws_both(runs, &["discard_recording", "start_recording"]);
        assert_eq!(page.lacking(runs), [], "{name}");
        let mut desk = page.desk();
        let at_rest = desk.keys();
        desk.tap(TAPPED);
        assert_eq!(later(&mut desk, 1_000), "start:  …", "{name}");
        desk.press_after(0, SECOND);
        assert_eq!(came(&mut desk), "discard start:  …", "{name}");
        assert_eq!(later(&mut desk, 2_000), ":  …", "{name}: spoken");
        assert_eq!(desk.phase(), HELD_DOWN, "{name}");
        desk.release_after(0, SECOND);
        assert_eq!(later(&mut desk, 500), "stop: ", "{name}");
        assert_eq!((desk.circle(), desk.keys()), (REST, at_rest), "{name}");
        assert_eq!(desk.differed(), 0, "{name}");
    }
}

/// A start while the first recording runs on, neither dropped nor ended, doesn't
/// run, however whole the rest is, and leaves that recording alone.
#[test]
fn a_start_over_a_recording_that_runs_on_does_not_run() {
    for machine in machines() {
        for steps in ["start_recording", "start_secret"] {
            let mut page = Page::of(machine, FIRST, machine.0 == KeyPlatform::Linux);
            let name = format!("{}, {steps}", page.name);
            let runs = page.down(TAPPED);
            page.draws_both(runs, &[steps]);
            let lacking = page.lacking(runs);
            let over = |lacks: &Lacks| {
                matches!(
                    lacks,
                    Lacks::Step {
                        need: Need::NoRecording,
                        ..
                    }
                )
            };
            assert!(lacking.iter().any(over), "{name}: {lacking:?}");
            let mut desk = page.desk();
            desk.tap(TAPPED);
            assert_eq!(later(&mut desk, 1_000), "start:  …", "{name}");
            desk.tap(SECOND);
            let did = came(&mut desk);
            assert!(did.starts_with(':') && did.ends_with('…'), "{name}: {did}");
        }
    }
}

/// On Linux [`SECOND`] is not heard in a recording where it is no key at rest: the
/// picture says so of its end, and the first recording goes on.
#[test]
fn on_linux_a_second_start_on_a_key_of_its_own_says_that_it_is_not_heard() {
    for library in LIBRARIES {
        let mut page = Page::of((KeyPlatform::Linux, library), FIRST, false);
        let down = page.down(FIRST);
        page.draws_both(down, &["discard_recording", "start_recording"]);
        let unheard =
            |lacks: &Lacks| matches!(lacks, Lacks::Fault { code, .. } if code == END_NOT_ON_LINUX);
        let lacking = page.lacking(down);
        assert!(
            !lacking.is_empty() && lacking.iter().all(unheard),
            "{lacking:?}"
        );
        let mut desk = page.desk();
        desk.press_after(100, FIRST);
        desk.press_after(40, SECOND);
        assert_eq!(came(&mut desk), format!("start: {SECOND} …"));
        desk.release_after(500, SECOND);
        desk.release_after(40, FIRST);
        assert_eq!(later(&mut desk, 500), "stop: ");
    }
}

/// The first key a person draws to hold, in a workflow where none holds a recording
/// yet: it starts one ahead. Held, it brings the text; let go of at once, there is
/// none, and the key goes on to the app in front where it was held back from it.
/// Also where it presses another key first.
#[test]
fn the_first_key_drawn_to_hold_starts_its_recording_ahead() {
    for machine in machines() {
        for begins in [&["start_secret"][..], &["send_key tab", "start_secret"]] {
            let held_back = machine == (KeyPlatform::Macos, LIBRARIES[0]);
            let mut page = Page::without_a_held_key(machine);
            let name = format!("{}, {begins:?}", page.name);
            let (starts, ahead) = page.draws(REST, "press", json!({ "new": 0 }), begins);
            let (shows, shown) =
                page.draws(ahead, "time", json!({ "new": 0 }), &["reveal_recording"]);
            let passes = format!("pass_key {SECOND}");
            let drops: &[&str] = match held_back {
                true => &["discard_recording", &passes],
                false => &["discard_recording"],
            };
            let rest = json!({ "circle": REST });
            let (dropped, _) = page.draws(ahead, "release", rest.clone(), drops);
            let ends = ["stop_recording", "recognize", "history", "insert"];
            let (ended, _) = page.draws(shown, "release", rest, &ends);
            for drawn in [&starts, &shows, &dropped, &ended] {
                assert_eq!(page.lacks(drawn), [], "{name}");
            }

            let mut desk = page.desk();
            let (spoken, tapped) = match held_back {
                true => ("reveal:  …", format!("start discard pass: {SECOND}")),
                false => (":  …", "start discard: ".to_string()),
            };
            // The key pressed first goes out with the text of this recording.
            let text = match begins.len() {
                1 => "stop: ",
                _ => "keys with the text [\"tab\"] stop: ",
            };
            desk.press_after(100, SECOND);
            assert_eq!(came(&mut desk), "start:  …", "{name}");
            assert_eq!(later(&mut desk, 1_000), spoken, "{name}: spoken");
            desk.release_after(0, SECOND);
            assert_eq!(later(&mut desk, 500), text, "{name}");
            desk.press_after(100, SECOND);
            desk.release_after(40, SECOND);
            assert_eq!(later(&mut desk, 500), tapped, "{name}: let go of at once");
            assert_eq!(desk.differed(), 0, "{name}");
        }
    }
}
