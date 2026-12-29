//! Another key for one box, the whole way: changed as the page "Workflow"
//! hands it over, stored and read again, its keys registered, pressed on a
//! keyboard that knows only what is registered, and heard by the coordinator
//! and by the run by the rules, down to what goes into the app in front.

use serde_json::{json, Value};

use super::today::outcome_in;
use super::workflow_proof::{library_name, system_name};
use super::workflow_states::{factory, Desk, WORK};
use super::*;
use crate::append_text::KeyPlatform;
use crate::key_sides::identical_press;
use crate::profile_layers::Scope;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::page::{edit, editing, values_of, EditableExit, WorkflowEdited};
use crate::workflow::templates::Template;
use crate::workflow::{stored, Origin, REST};

/// One system, one keyboard library and whichever decides, and the settings
/// there as the page changes them.
struct At {
    who: DecidedBy,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    settings: AppSettings,
    scope: Scope,
    name: String,
}

impl At {
    fn exits(&self) -> Vec<EditableExit> {
        let page = editing(&self.settings, &self.scope, self.platform).unwrap();
        assert!(page.runs, "{}: the workflow runs", self.name);
        page.exits
    }

    /// The exit out of `from` by `on` of `keys`.
    fn exit(&self, from: u32, on: &str, keys: &str) -> EditableExit {
        let mut exits = self.exits().into_iter();
        let found = exits.find(|exit| {
            let named = exit.keys.as_deref().unwrap_or_default();
            exit.from == from && exit.on == on && identical_press(named, keys)
        });
        found.unwrap_or_else(|| panic!("{}: no {on} of {keys} out of {from}", self.name))
    }

    /// The state in which the recording a tap of `start` began runs on.
    fn free(&self, start: &str) -> u32 {
        let down = self.exit(REST, "press", start).to;
        self.exit(down, "release", start).to
    }

    fn try_put(
        &self,
        exit: &EditableExit,
        keys: &str,
    ) -> Result<(AppSettings, WorkflowEdited), String> {
        let change = json!({ "op": "change_key", "exits": [exit.id], "keys": keys });
        self.try_make(&change)
    }

    fn try_make(&self, change: &Value) -> Result<(AppSettings, WorkflowEdited), String> {
        let mut settings = self.settings.clone();
        let done = edit(&mut settings, &self.scope, change, self.platform)?;
        stored::settle(&mut settings, self.platform, None);
        let file = serde_json::to_string(&settings).unwrap();
        let mut read = serde_json::from_str(&file).unwrap();
        stored::settle(&mut read, self.platform, None);
        Ok((read, done))
    }

    /// Puts the box `exit` on `keys` and stores it.
    fn put(&mut self, exit: &EditableExit, keys: &str) -> WorkflowEdited {
        let (settings, done) = self.try_put(exit, keys).unwrap_or_else(|refused| {
            panic!("{}: {exit:?} on {keys}: {refused}", self.name);
        });
        self.settings = settings;
        done
    }

    fn desk(&self) -> Desk {
        let mut desk = Desk::new(&self.settings, self.platform, self.library);
        if self.who == DecidedBy::Rules {
            desk = desk.by_rules();
        }
        if let Scope::Profile { id } = &self.scope {
            desk.profile(Some(id));
        }
        desk.did();
        desk
    }

    /// What goes into the app in front as `end` ends a recording: whether it
    /// is inserted, and post-processed.
    fn inserts(&self, end: &EditableExit) -> (bool, bool) {
        let values = values_of(&self.settings, &self.scope).unwrap();
        let Some(Origin::Ends(stands_for)) = self.origin(end) else {
            panic!("{}: {end:?} ends nothing", self.name);
        };
        let spoken = end.phase == "instruction";
        let outcome = outcome_in(&values, self.platform, "transcribe", &stands_for, spoken);
        (outcome.insert, outcome.post.is_some())
    }

    fn origin(&self, exit: &EditableExit) -> Option<Origin> {
        let values = values_of(&self.settings, &self.scope).unwrap();
        let kept = crate::workflow::make(
            &values,
            self.settings.hold_threshold_ms,
            self.platform,
            self.library,
        );
        kept.made.origins.get(&exit.id).cloned()
    }
}

/// The factory's workflow, or `template`'s, changed in the defaults and in a
/// profile, on `systems` with both keyboard libraries, with the coordinator
/// and with the rules deciding.
fn on_each(systems: &[KeyPlatform], template: Option<Template>, check: impl Fn(&mut At)) {
    let of_the_profile = Scope::Profile {
        id: WORK.to_string(),
    };
    for who in [DecidedBy::Coordinator, DecidedBy::Rules] {
        for platform in systems.iter().copied() {
            for library in [
                KeyboardImplementation::HandyKeys,
                KeyboardImplementation::Tauri,
            ] {
                for scope in [Scope::Defaults, of_the_profile.clone()] {
                    let played = || {
                        let mut settings = factory(platform, library);
                        if let Some(template) = template {
                            let layer = match &scope {
                                Scope::Profile { id } => id.as_str(),
                                _ => DEFAULT_PROFILE_ID,
                            };
                            let made =
                                stored::apply_template(&mut settings, layer, template, platform);
                            made.unwrap();
                            stored::settle(&mut settings, platform, None);
                        }
                        let (system, library_is) = (system_name(platform), library_name(library));
                        let name = format!("{who:?}, {system}, {library_is}, {scope:?}");
                        check(&mut At {
                            who,
                            platform,
                            library,
                            settings,
                            scope: scope.clone(),
                            name,
                        });
                    };
                    // A template's lists are checked by the rules of the
                    // system the app says it runs on.
                    crate::settings::on_system(platform, || who.while_it_decides(played));
                }
            }
        }
    }
}

const WITH_KEYS_IN_A_RECORDING: [KeyPlatform; 2] = [KeyPlatform::Macos, KeyPlatform::Windows];

/// The kinds of what was done, one word each.
fn kinds(did: Vec<String>) -> Vec<String> {
    let first = |what: String| what.split(' ').next().unwrap_or_default().to_string();
    did.into_iter().map(first).collect()
}

const DICTATED: [&str; 2] = ["start_recording", "stop_recording"];

/// The user's first case: the end ⌃Space goes to ⌃⌥S. ⌃Space starts as ever,
/// tapped and held, and ends nothing that a tap began; ⌃⌥S does.
#[test]
fn an_end_on_another_key_ends_and_the_start_stays_where_it_was() {
    on_each(&WITH_KEYS_IN_A_RECORDING, None, |at| {
        for new in ["ctrl+alt+s", "alt+l"] {
            let before = at.settings.clone();
            let free = at.free("ctrl+space");
            let end = at.exit(free, "press", "ctrl+space");
            let done = at.put(&end, new);
            let name = format!("{}, {new}", at.name);
            assert!(done.stays.is_some(), "{name}");
            let starts = at.exits();
            let starts = starts.iter().filter(|exit| exit.from == REST);
            let starts = starts.filter(|exit| exit.on == "press");
            let starts: Vec<_> = starts.map(|exit| exit.keys.clone().unwrap()).collect();
            assert!(!starts.contains(&new.to_string()), "{name}: {starts:?}");

            let mut desk = at.desk();
            for round in 0..2 {
                desk.tap("ctrl+space");
                assert!(desk.records(), "{name}, {round}: ⌃Space starts");
                desk.tap("ctrl+space");
                assert!(desk.records(), "{name}, {round}: ⌃Space ends nothing here");
                desk.tap(new);
                assert!(!desk.records(), "{name}, {round}: {new} ends");
                assert_eq!(kinds(desk.did()), DICTATED, "{name}, {round}");
            }
            // It ends as the box did: inserted, and post-processed.
            assert_eq!(
                at.inserts(&at.exit(free, "press", new)),
                (true, true),
                "{name}"
            );
            // Held, ⌃Space ends with its release, as spoken.
            desk.press("ctrl+space");
            desk.until(desk.now + 1_000);
            assert!(desk.records(), "{name}");
            desk.release("ctrl+space");
            assert!(!desk.records(), "{name}: let go of, it ends");
            assert_eq!(kinds(desk.did()), DICTATED, "{name}");
            // At rest the new key is the app's in front.
            desk.reached();
            desk.tap(new);
            assert_eq!(desk.reached(), [new], "{name}");
            assert!(!desk.records(), "{name}");
            at.settings = before;
        }
    });
}

/// The user's second case: ⌃⇧Space, which holds a recording, goes to ⌃⇧D. The
/// way of ⌃Space, with its end after an instruction, stays as it is.
#[test]
fn a_start_on_another_key_takes_no_end_on_the_way_of_the_other_start_along() {
    on_each(
        &WITH_KEYS_IN_A_RECORDING,
        Some(Template::SeparateKeys),
        |at| {
            let (old, new) = ("ctrl+shift+space", "ctrl+shift+d");
            let start = at.exit(REST, "press", old);
            // ⌃⇧Space ends a recording of ⌃Space, too: that box is another.
            let free = at.exit(REST, "press", "ctrl+space").to;
            let end = at.exit(free, "press", "ctrl+space");
            let too = at.exit(free, "press", old).id;
            at.settings = at
                .try_make(&json!({ "op": "several", "edits": [
                    { "op": "set_steps", "exit": too, "steps": end.steps },
                    { "op": "set_target", "exit": too, "to": { "circle": REST } },
                ] }))
                .unwrap()
                .0;
            let ends_the_other = |at: &At| {
                let mut desk = at.desk();
                desk.tap("ctrl+space");
                assert!(desk.records(), "{}", at.name);
                desk.tap(old);
                (desk.records(), kinds(desk.did()))
            };
            let ended = ends_the_other(at);
            let dictated = DICTATED.map(str::to_string).to_vec();
            assert_eq!(ended, (false, dictated), "{}", at.name);
            let of_the_other = |at: &At| -> Vec<EditableExit> {
                let exits = at.exits().into_iter();
                let on_it = |exit: &EditableExit| exit.keys.as_deref() == Some("ctrl+space");
                exits.filter(on_it).collect()
            };
            let before = of_the_other(at);
            at.put(&start, new);
            assert_eq!(ends_the_other(at), ended, "{}", at.name);
            let steps = |exits: Vec<EditableExit>| -> Vec<(String, Value)> {
                exits
                    .into_iter()
                    .map(|exit| (exit.on, exit.steps))
                    .collect()
            };
            assert_eq!(steps(of_the_other(at)), steps(before), "{}", at.name);

            let mut desk = at.desk();
            desk.press(new);
            desk.until(desk.now + 1_000);
            assert!(desk.records(), "{}: {new} holds", at.name);
            desk.release(new);
            assert!(!desk.records(), "{}", at.name);
            // With the library that holds a key back it begins secretly.
            let did = kinds(desk.did());
            assert!(did[0].starts_with("start_"), "{}: {did:?}", at.name);
            assert_eq!(did.last().unwrap(), "stop_recording", "{}", at.name);
            desk.reached();
            desk.tap(old);
            assert_eq!(desk.reached(), [old], "{}: off the old key", at.name);
            desk.tap("ctrl+space");
            assert!(desk.records(), "{}", at.name);
            desk.tap("ctrl+space");
            assert!(!desk.records(), "{}", at.name);
            assert_eq!(kinds(desk.did()), DICTATED, "{}", at.name);
        },
    );
}

/// A start tapped and held does what it did, and the end is where it was.
#[test]
fn a_start_on_another_key_is_tapped_and_held_as_before() {
    on_each(&WITH_KEYS_IN_A_RECORDING, None, |at| {
        let (old, new) = ("ctrl+space", "ctrl+f9");
        let start = at.exit(REST, "press", old);
        at.put(&start, new);
        let mut desk = at.desk();
        desk.press(new);
        desk.until(desk.now + 1_000);
        desk.release(new);
        assert!(!desk.records(), "{}: held", at.name);
        assert_eq!(kinds(desk.did()), DICTATED, "{}", at.name);
        desk.tap(new);
        assert!(desk.records(), "{}", at.name);
        desk.tap(new);
        assert!(desk.records(), "{}: it only starts", at.name);
        desk.tap(old);
        assert!(!desk.records(), "{}", at.name);
        assert_eq!(kinds(desk.did()), DICTATED, "{}", at.name);
    });
}

/// As measured in the core before: a key other boxes had already was theirs
/// too from then on, and put back it took them along.
#[test]
fn a_key_other_boxes_have_already_is_taken_and_given_back_alone() {
    on_each(&WITH_KEYS_IN_A_RECORDING, None, |at| {
        let before = at.exits();
        let free = at.free("ctrl+space");
        let spoken = at.exit(free, "press", "tab").to;
        let new = "ctrl+alt+s";
        for from in [spoken, free] {
            at.put(&at.exit(from, "press", "ctrl+space"), new);
        }
        // Back again one by one: the other stays where it is meanwhile.
        at.put(&at.exit(free, "press", new), "ctrl+space");
        at.put(&at.exit(spoken, "press", new), "ctrl+space");
        let keys = |exits: Vec<EditableExit>| -> Vec<(String, Option<String>)> {
            exits.into_iter().map(|exit| (exit.id, exit.keys)).collect()
        };
        assert_eq!(keys(at.exits()), keys(before), "{}", at.name);
    });
}

/// On Linux no key is registered for a recording alone: an end can't go to a
/// key that isn't one at rest, nor stay on one that no longer is. Either is
/// refused, and the key goes to the new one at every box at once.
#[test]
fn on_linux_a_box_that_would_leave_an_end_unheard_is_refused_and_every_box_goes() {
    on_each(&[KeyPlatform::Linux], None, |at| {
        let (old, new) = ("ctrl+alt+space", "ctrl+f9");
        let free = at.free(old);
        let refused = |at: &At, exit: &EditableExit| at.try_put(exit, new).err();
        let end = at.exit(free, "press", old);
        let start = at.exit(REST, "press", old);
        let of_the_end = refused(at, &end);
        assert_eq!(
            of_the_end.as_deref(),
            Some("end-not-on-linux:ctrl+f9"),
            "{}",
            at.name
        );
        let of_the_start = refused(at, &start);
        let unheard = format!("end-not-on-linux:{old}");
        assert_eq!(of_the_start, Some(unheard), "{}", at.name);

        let rename = json!({ "op": "rename_key", "from": old, "to": new });
        at.settings = at.try_make(&rename).unwrap().0;
        let mut desk = at.desk();
        desk.tap(new);
        assert!(desk.records(), "{}", at.name);
        desk.tap(new);
        assert!(!desk.records(), "{}", at.name);
        assert_eq!(kinds(desk.did()), DICTATED, "{}", at.name);
    });
}
