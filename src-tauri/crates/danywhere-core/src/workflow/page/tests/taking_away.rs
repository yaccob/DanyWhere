//! Taking boxes away as a person does on the page, in any order, until only
//! rest is left (user, 2026-12-27): never refused, the picture shows what the
//! file holds after each, and undo gives every state before back.

use std::collections::BTreeSet;
use std::ops::Range;

use super::*;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::edit::ByCommand;
use crate::workflow::templates::Template;
use crate::workflow::tests::random_lists::{random_values, Numbers};
use crate::workflow::view::view;

pub(super) const SYSTEMS: [KeyPlatform; 3] =
    [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
pub(super) const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];
pub(super) const DEFAULTS: Scope = Scope::Defaults;

/// The page on `platform` with a new installation's settings.
pub(super) struct Page {
    pub(super) settings: AppSettings,
    scope: Scope,
    platform: KeyPlatform,
}

impl Page {
    pub(super) fn new(platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        let facts = SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        };
        let mut settings = crate::settings::loaded_for(&facts, json!({}));
        settings.keyboard_implementation = library;
        stored::settle(&mut settings, platform, None);
        Self {
            settings,
            scope: DEFAULTS,
            platform,
        }
    }

    pub(super) fn reads(&self) -> WorkflowEditing {
        editing(&self.settings, &self.scope, self.platform).unwrap()
    }

    pub(super) fn make(&mut self, change: &Value) -> Result<WorkflowEdited, String> {
        let done = edit(&mut self.settings, &self.scope, change, self.platform)?;
        stored::settle(&mut self.settings, self.platform, None);
        Ok(done)
    }

    pub(super) fn made(&mut self, change: Value) -> WorkflowEdited {
        self.make(&change)
            .unwrap_or_else(|code| panic!("{change}: {code}"))
    }

    pub(super) fn remove(&mut self, exit: &str) -> Result<WorkflowEdited, String> {
        self.make(&json!({ "op": "remove_exit", "exit": exit }))
    }

    /// What the file holds of the layer: its workflow, lists and mode.
    fn holds(&self) -> Value {
        let mut values = match &self.scope {
            Scope::Defaults => serde_json::to_value(&self.settings.default_values).unwrap(),
            Scope::Profile { id } => {
                let mut profiles = self.settings.profiles.iter();
                serde_json::to_value(profiles.find(|one| &one.id == id).unwrap()).unwrap()
            }
        };
        // The note of what a workflow was made from isn't part of what it
        // does; the exits, their entries and the lists are.
        for at in ["/workflow", "/values/workflow"] {
            if let Some(Value::Object(workflow)) = values.pointer_mut(at) {
                workflow.remove(stored::FROM_LISTS);
                workflow.remove(crate::workflow::edit::STANDS_FOR);
            }
        }
        values
    }

    /// The exits the picture shows.
    fn drawn(&self) -> BTreeSet<String> {
        let view = view(&self.settings, &self.scope, self.platform, false).unwrap();
        let ways = view.diagram.transitions.into_iter();
        ways.filter_map(|way| way.exit).collect()
    }

    /// The exits a key takes that the picture doesn't show.
    pub(super) fn hidden(&self) -> BTreeSet<String> {
        self.hidden_in(&self.drawn())
    }

    /// [`Self::hidden`] in the picture that shows `drawn`.
    /// Not those of a state a command from outside leads to, which the picture
    /// leaves out where no key does and which work all the same.
    fn hidden_in(&self, drawn: &BTreeSet<String>) -> BTreeSet<String> {
        let exits = self.reads().exits;
        let commands = exits.iter().filter(|exit| exit.on == "command");
        let mut by_command: BTreeSet<u32> = commands.map(|exit| exit.to).collect();
        by_command.remove(&0);
        loop {
            let further: Vec<u32> = exits
                .iter()
                .filter(|exit| by_command.contains(&exit.from))
                .map(|exit| exit.to)
                .filter(|to| *to != 0 && !by_command.contains(to))
                .collect();
            if further.is_empty() {
                break;
            }
            by_command.extend(further);
        }
        exits
            .into_iter()
            .filter(|exit| exit.on != "command" && !by_command.contains(&exit.from))
            .map(|exit| exit.id)
            .filter(|id| !drawn.contains(id))
            .collect()
    }

    /// The key that leads out of rest on `keys` into a new state, and the one
    /// that leads back from there.
    fn add_state(&mut self, from: u32, keys: &str, back: &str) {
        self.made(json!({ "op": "several", "edits": [
            { "op": "add_exit", "from": { "circle": from }, "on": "press", "keys": keys,
              "to": { "new": 0 }, "steps": [], "like": null },
            { "op": "add_exit", "from": { "new": 0 }, "on": "press", "keys": back,
              "to": { "circle": 0 }, "steps": [], "like": null },
        ] }));
    }

    /// The exit on a press of `keys` out of `from`.
    fn press(&self, from: u32, keys: &str) -> EditableExit {
        let mut exits = self.reads().exits.into_iter();
        exits
            .find(|exit| {
                exit.from == from && exit.on == "press" && exit.keys.as_deref() == Some(keys)
            })
            .unwrap_or_else(|| panic!("{keys} out of {from}"))
    }

    fn hints(&self) -> Vec<(String, bool)> {
        view(&self.settings, &self.scope, self.platform, false)
            .unwrap()
            .hints
            .into_iter()
            .map(|hint| (hint.code, hint.error))
            .collect()
    }
}

fn each(check: impl Fn(Page)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            check(Page::new(platform, library));
        }
    }
}

/// The user's own case: the last box of a branch goes, its state stays
/// without a way out, the workflow runs, and the box before it goes too.
#[test]
fn the_last_box_of_a_branch_goes_and_then_the_one_before_it() {
    each(|mut page| {
        let whole = page.holds();
        page.add_state(0, "ctrl+f6", "ctrl+f7");
        let into = page.press(0, "ctrl+f6");
        let back = page.press(into.to, "ctrl+f7");
        let branch = page.holds();
        let done = page.remove(&back.id).unwrap();
        assert_eq!(done.told, Told::Changed);
        let now = page.reads();
        assert!(now.runs, "the workflow with the state runs");
        assert!(now.circles.contains(&into.to), "the state stays");
        let says = ("no-way-to-rest".to_string(), false);
        assert!(page.hints().contains(&says), "{:?}", page.hints());
        // Taken back, it is as it was; and once more on to the front.
        page.made(done.undo.unwrap());
        assert_eq!(page.holds(), branch);
        page.remove(&back.id).unwrap();
        page.remove(&into.id).unwrap();
        assert_eq!(page.holds(), whole);
        assert!(!page.hints().contains(&says));
    });
}

/// The branch of a run through the app (2026-12-27), taken away from its end:
/// ⌥Space down and up, then Space records, and Space ends it; ⌥Space again
/// leads back. Beside it the way back the form once added where ⌥Space is
/// down still: no picture showed it, since that key can't go down there.
#[test]
fn a_branch_with_its_releases_goes_from_its_end() {
    each(|mut page| {
        let exits = page.reads().exits;
        let end = exits.iter().find(|exit| {
            exit.phase == "text"
                && exit.on == "press"
                && rests(&exits, exit.to)
                && exit.end.is_some()
        });
        let end = end.expect("a press ends a text recording").clone();
        let whole = page.holds();
        let adds = |from: Value, on: &str, keys: &str, to: Value, steps: Value, like: Value| {
            json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
                    "steps": steps, "like": like })
        };
        let new = |nr: u32| json!({ "new": nr });
        let rest = json!({ "circle": 0 });
        const BRANCH: &str = "option+f9";
        page.made(json!({ "op": "several", "edits": [
            adds(rest.clone(), "press", BRANCH, new(3), json!([]), json!(null)),
            adds(new(3), "press", BRANCH, rest.clone(), json!([]), json!(null)),
        ] }));
        let down = page.press(0, BRANCH).to;
        let unseen = page.press(down, BRANCH);
        let done = page.made(json!({ "op": "several", "edits": [
            adds(json!({ "circle": down }), "release", BRANCH, new(7), json!([]), json!(null)),
            adds(new(7), "press", BRANCH, rest.clone(), json!([]), json!(null)),
            adds(new(7), "press", "space", new(8), json!([{ "do": "start_recording" }]),
                 json!(null)),
            adds(new(8), "release", "space", new(9), json!([]), json!(null)),
            adds(new(9), "press", "space", rest, end.steps.clone(), json!(end.id)),
        ] }));
        // With its release the key can't go down there any more.
        let told = Told::RemovedWith {
            circles: vec![],
            exits: vec![unseen.id.clone()],
            by_command: ByCommand::default(),
        };
        assert_eq!(done.told, told);
        // An older version stored it all the same.
        let id = "w99".to_string();
        let values = page.settings.default_values.as_mut().unwrap();
        let exits = values.workflow.as_mut().unwrap()["exits"].as_array_mut();
        exits.unwrap().push(
            json!({ "id": id, "from": down, "on": "press", "keys": BRANCH,
                                    "to": 0, "steps": [] }),
        );
        crate::profile_layers::propagate(&mut page.settings);
        let release = |page: &Page, from: u32| {
            let mut exits = page.reads().exits.into_iter();
            let found = exits.find(|exit| exit.from == from && exit.on == "release");
            found.expect("its release")
        };
        let up = release(&page, down);
        let records = page.press(up.to, "space");
        let runs_on = release(&page, records.to);
        let stop = page.press(runs_on.to, "space");
        assert!(page.reads().runs);
        assert!(page.hidden().contains(&id));
        let built = page.holds();
        let mut undo = Vec::new();
        for (exit, state) in [
            (&stop, None),
            (&runs_on, Some(runs_on.to)),
            (&records, Some(records.to)),
            (&page.press(up.to, BRANCH), None),
        ] {
            let done = page.remove(&exit.id);
            let done = done.unwrap_or_else(|code| panic!("{exit:?}: {code}"));
            // A state whose last way in went is gone too.
            let told = state.map_or(Told::Changed, |state| Told::RemovedWith {
                circles: vec![state],
                exits: vec![],
                by_command: ByCommand::default(),
            });
            assert_eq!(done.told, told, "{exit:?}");
            assert!(page.reads().runs);
            undo.push(done.undo.unwrap());
        }
        // The release: what stood behind it and what nobody saw go, told.
        let done = page.remove(&up.id).unwrap();
        let told = Told::RemovedWith {
            circles: vec![up.to],
            exits: vec![id.clone()],
            by_command: ByCommand::default(),
        };
        assert_eq!(done.told, told);
        assert!(!page.drawn().contains(&id));
        undo.push(done.undo.unwrap());
        for back in undo.into_iter().rev() {
            page.made(back);
        }
        assert_eq!(page.holds(), built);
        // The same release alone takes all behind it along.
        page.remove(&up.id).unwrap();
        let left: Vec<EditableExit> = page.reads().exits;
        let branch = |exit: &&EditableExit| exit.from == down || exit.to == down;
        assert_eq!(left.iter().filter(branch).count(), 1, "{left:?}");
        page.remove(&page.press(0, BRANCH).id).unwrap();
        assert_eq!(page.holds(), whole);
    });
}

/// A change takes along what it makes impossible: the release of a key that
/// another one led in place of. It is told, and undone with the change.
#[test]
fn a_change_takes_along_what_can_t_happen_any_more() {
    each(|mut page| {
        const KEY: &str = "ctrl+f9";
        let adds = |from: Value, on: &str, keys: &str| {
            json!({ "op": "add_exit", "from": from, "on": on, "keys": keys,
                    "to": { "circle": 0 }, "steps": [], "like": null })
        };
        let mut into = adds(json!({ "circle": 0 }), "press", KEY);
        into["to"] = json!({ "new": 1 });
        page.made(json!({ "op": "several", "edits": [
            into,
            adds(json!({ "new": 1 }), "release", KEY),
            adds(json!({ "new": 1 }), "press", "ctrl+f8"),
        ] }));
        let built = page.holds();
        let into = page.press(0, KEY);
        let mut exits = page.reads().exits.into_iter();
        let release = exits
            .find(|exit| exit.from == into.to && exit.on == "release")
            .unwrap();
        let other = json!({ "op": "set_event", "exit": into.id, "on": "press", "keys": "ctrl+f7" });
        // Where a complete workflow waits for both keys to go up, that state
        // goes too, and is told: it isn't of the changed box's key alone.
        let changed = into.to;
        let by_hand = |page: &Page, told: Told| match told {
            Told::RemovedWith {
                circles,
                exits,
                by_command,
            } => {
                let had = page.reads().exits;
                let is_drawn = |circle| [0, changed].contains(&circle);
                let waits = |circle: u32| !is_drawn(circle) && rests(&had, circle);
                let of = |id: &String| had.iter().any(|one| one.id == *id && waits(one.from));
                Told::RemovedWith {
                    circles: circles
                        .into_iter()
                        .filter(|circle| !waits(*circle))
                        .collect(),
                    exits: exits.into_iter().filter(|id| !of(id)).collect(),
                    by_command,
                }
            }
            told => told,
        };
        let before = page.copy();
        let done = page.made(other.clone());
        let told = Told::RemovedWith {
            circles: vec![],
            exits: vec![release.id.clone()],
            by_command: ByCommand::default(),
        };
        assert_eq!(by_hand(&before, done.told), told);
        assert!(page.reads().runs);
        page.made(done.undo.unwrap());
        assert_eq!(page.holds(), built);
        // Also where what goes along was the last way to rest.
        let stays = page.press(into.to, "ctrl+f8").id;
        let itself = json!({ "circle": into.to });
        let led = page.made(json!({ "op": "set_target", "exit": stays, "to": itself }));
        let before = page.copy();
        let done = page.made(other.clone());
        assert_eq!(by_hand(&before, done.told), told);
        let says = ("no-way-to-rest".to_string(), false);
        assert!(page.hints().contains(&says));
        // What the change itself makes impossible is refused, not dropped.
        let never = adds(json!({ "circle": into.to }), "release", KEY);
        let refused = page.make(&never).unwrap_err();
        assert!(refused.contains("release-without-press"), "{refused}");
        page.made(done.undo.unwrap());
        page.made(led.undo.unwrap());
        assert_eq!(page.holds(), built);
        // Where nothing but that release is left, the state only waits for a
        // key that is up: the box stays as it is, the run goes on over it, and
        // so it is drawn, come to by the key that leads there now.
        page.remove(&stays).unwrap();
        let built = page.holds();
        let had = page.reads().exits;
        let done = page.made(other);
        assert_eq!(done.told, Told::Changed);
        let now = page.reads();
        assert!(now.runs);
        let box_of = |exits: &[EditableExit]| {
            let mut exits = exits.iter();
            exits.find(|exit| exit.id == release.id).cloned()
        };
        assert_eq!(box_of(&now.exits), box_of(&had));
        assert!(!page.hints().contains(&says), "{:?}", page.hints());
        assert_eq!(page.hidden(), BTreeSet::new());
        let view = view(&page.settings, &page.scope, page.platform, false).unwrap();
        let way = |id: &str| {
            let mut ways = view.diagram.transitions.iter();
            ways.find(|way| way.exit.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("{id} isn't drawn"))
        };
        let there = way(&into.id).to.expect("it leads into the state");
        let state = &view.diagram.states[there as usize];
        assert_eq!((state.circle, state.held.len()), (into.to, 0));
        let on = way(&release.id);
        assert_eq!((on.from, on.to), (there, None));
        assert_eq!(view.no_way_to_rest, vec![]);
        page.made(done.undo.unwrap());
        assert_eq!(page.holds(), built);
    });
}

/// What is added still has to lead back to rest, but for a new state with a key
/// down, which is let go of next, and one that leads where there was no way on
/// before. A box only led elsewhere may leave a state without one, as a box
/// taken away may, and Undo brings it back.
#[test]
fn what_is_added_or_led_elsewhere_may_have_no_way_back_to_rest() {
    each(|mut page| {
        let on = |on: &str, from: Value, keys: &str, to: Value| {
            json!({ "op": "add_exit", "from": from, "on": on, "keys": keys,
                    "to": to, "steps": [], "like": null })
        };
        let adds = |from: Value, keys: &str, to: Value| on("press", from, keys, to);
        let alone = adds(json!({ "circle": 0 }), "ctrl+f6", json!({ "new": 0 }));
        let begun = page.made(alone);
        let state = page.press(0, "ctrl+f6").to;
        assert!(page.reads().runs);
        assert!(page
            .hints()
            .contains(&("no-way-to-rest".to_string(), false)));
        let let_go = on(
            "release",
            json!({ "circle": state }),
            "ctrl+f6",
            json!({ "new": 0 }),
        );
        let more = page.made(let_go);
        assert!(page.reads().runs);
        page.made(more.undo.unwrap());
        // Held on, or with one of two keys let go of, a key is down still.
        for changes in [
            vec![on(
                "time",
                json!({ "circle": state }),
                "ctrl+f6",
                json!({ "new": 0 }),
            )],
            vec![
                on(
                    "press",
                    json!({ "circle": state }),
                    "ctrl+f5",
                    json!({ "new": 1 }),
                ),
                on(
                    "release",
                    json!({ "new": 1 }),
                    "ctrl+f5",
                    json!({ "new": 0 }),
                ),
            ],
        ] {
            let more = page.made(json!({ "op": "several", "edits": changes }));
            assert!(page.reads().runs);
            page.made(more.undo.unwrap());
        }
        page.made(on(
            "release",
            json!({ "circle": state }),
            "ctrl+f6",
            json!({ "circle": 0 }),
        ));
        page.remove(&page.press(0, "ctrl+f6").id).unwrap();
        assert!(begun.undo.is_some());
        page.add_state(0, "ctrl+f6", "ctrl+f7");
        page.add_state(0, "ctrl+f8", "ctrl+f9");
        let dead = page.press(0, "ctrl+f6").to;
        let other = page.press(0, "ctrl+f8").to;
        let back = page.press(dead, "ctrl+f7").id;
        page.remove(&back).unwrap();
        // The other state, led into the dead one, would lose its way.
        let led = json!({ "op": "set_target", "exit": page.press(other, "ctrl+f9").id,
                          "to": { "circle": dead } });
        let before = page.holds();
        let undo = page.made(led).undo.unwrap();
        let without_way = |page: &Page| {
            let mut hints = page.hints().into_iter();
            hints.any(|(code, _)| code == "no-way-to-rest")
        };
        assert!(page.reads().runs && without_way(&page));
        page.made(undo);
        assert_eq!(page.holds(), before);
        let further = adds(json!({ "circle": dead }), "ctrl+f10", json!({ "new": 0 }));
        // One that leads back where it came from loses none.
        page.made(json!({ "op": "several", "edits": [
            further, adds(json!({ "new": 0 }), "ctrl+f11", json!({ "circle": dead })),
        ] }));
        assert!(page.reads().runs);
        // And what is missing may be added.
        page.made(adds(
            json!({ "circle": dead }),
            "ctrl+f7",
            json!({ "circle": 0 }),
        ));
        assert!(!without_way(&page));
    });
}

/// Which box goes next.
#[derive(Clone, Copy, Debug)]
enum Order {
    FromBehind,
    FromTheFront,
    Any,
}

/// Takes every exit of `page` away in `order`, one at a time, and back again;
/// how many went along with another.
fn down_to_rest(page: &mut Page, order: Order, numbers: &mut Numbers, what: &str) -> usize {
    let mut undo: Vec<(Value, Value)> = Vec::new();
    let mut drawn = page.drawn();
    // What the picture never showed, such as a press that does nothing.
    let hidden: BTreeSet<String> = page
        .reads()
        .exits
        .into_iter()
        .map(|exit| exit.id)
        .filter(|id| !drawn.contains(id))
        .collect();
    let mut along = 0;
    loop {
        let exits = page.reads().exits;
        if exits.is_empty() {
            break;
        }
        let at = match order {
            Order::FromBehind => exits.len() - 1,
            Order::FromTheFront => 0,
            Order::Any => numbers.below(exits.len()),
        };
        let exit = exits[at].clone();
        let what = format!("{what}, {order:?}, {exit:?}");
        let before = page.holds();
        let done = page
            .remove(&exit.id)
            .unwrap_or_else(|code| panic!("{what}: refused with {code}"));
        let left: BTreeSet<String> = page.reads().exits.into_iter().map(|one| one.id).collect();
        // The release of an end's key before rest is part of the end's box.
        let of_an_end = |id: &String| {
            let mut exits_before = exits.iter();
            let from = exits_before.find(|one| one.id == *id).map(|one| one.from);
            from.is_some_and(|from| from != 0 && rests(&exits, from))
        };
        let gone: BTreeSet<String> = exits
            .iter()
            .map(|one| one.id.clone())
            .filter(|id| *id != exit.id && !left.contains(id) && !of_an_end(id))
            .collect();
        // What went along is told.
        let told: BTreeSet<String> = match &done.told {
            Told::RemovedWith { exits, .. } => {
                exits.iter().filter(|id| !of_an_end(id)).cloned().collect()
            }
            _ => BTreeSet::new(),
        };
        assert_eq!(told, gone, "{what}");
        along += gone.len();
        let now = page.reads();
        assert!(now.runs, "{what}: what is stored runs");
        let shows = page.drawn();
        let new: Vec<String> = page
            .hidden_in(&shows)
            .difference(&hidden)
            .cloned()
            .collect();
        let rows = read_again::rows_to(page, &new);
        assert_eq!(
            new,
            Vec::<String>::new(),
            "{what}: stored and not shown, {rows:?}"
        );
        let more: Vec<String> = shows.difference(&drawn).cloned().collect();
        assert_eq!(
            more,
            Vec::<String>::new(),
            "{what}: boxes nobody saw before"
        );
        drawn = shows;
        undo.push((done.undo.unwrap(), before));
    }
    assert_eq!(page.reads().circles, vec![0], "{what}: only rest is left");
    let shown = view(&page.settings, &page.scope, page.platform, false).unwrap();
    assert_eq!(shown.diagram.states.len(), 1, "{what}");
    while let Some((back, before)) = undo.pop() {
        page.make(&back)
            .unwrap_or_else(|code| panic!("{what}: undo refused with {code}"));
        assert_eq!(page.holds(), before, "{what}: undone");
    }
    along
}

/// A few states and boxes added as the page's form adds them; what it
/// refuses isn't there.
fn built_up(page: &mut Page, numbers: &mut Numbers) {
    const KEYS: [&str; 6] = [
        "ctrl+f6",
        "ctrl+f7",
        "ctrl+f8",
        "option+f9",
        "ctrl+space",
        "ctrl+f10",
    ];
    for _ in 0..8 {
        let now = page.reads();
        let from = now.circles[numbers.below(now.circles.len())];
        let to = now.circles[numbers.below(now.circles.len())];
        let like =
            (!now.exits.is_empty()).then(|| now.exits[numbers.below(now.exits.len())].clone());
        let key = |numbers: &mut Numbers| KEYS[numbers.below(KEYS.len())];
        let on = ["press", "press", "press", "release", "time"][numbers.below(5)];
        let steps = |like: &Option<EditableExit>| {
            like.as_ref().map_or(json!([]), |like| like.steps.clone())
        };
        let id = like.as_ref().map(|like| like.id.clone());
        let change = match numbers.below(3) {
            0 => json!({ "op": "several", "edits": [
                { "op": "add_exit", "from": { "circle": from }, "on": on,
                  "keys": key(numbers), "to": { "new": 0 }, "steps": [], "like": null },
                { "op": "add_exit", "from": { "new": 0 }, "on": "press",
                  "keys": key(numbers), "to": { "circle": to }, "steps": [], "like": null },
            ] }),
            1 => json!({ "op": "add_exit", "from": { "circle": from }, "on": on,
                "keys": key(numbers), "to": { "circle": to }, "steps": steps(&like),
                "like": id }),
            _ => json!({ "op": "add_exit", "from": { "circle": from }, "on": on,
                "keys": key(numbers), "to": { "circle": to }, "steps": [], "like": null }),
        };
        let _ = page.make(&change);
    }
}

/// The factory's workflow and the templates', as they are and built up
/// further, in `orders` of the three orders each, with the settings each system
/// starts with, whichever this computer has.
fn any_workflow(orders: usize) {
    for system in SYSTEMS {
        crate::settings::on_system(system, || any_workflow_of(system, orders));
    }
}

fn any_workflow_of(system: KeyPlatform, orders: usize) {
    const ORDERS: [Order; 3] = [Order::FromBehind, Order::FromTheFront, Order::Any];
    let mut numbers = Numbers(0x5eed_2026_1227);
    let (mut along, mut turn) = (0, 0);
    for platform in SYSTEMS {
        for library in LIBRARIES {
            for template in [
                None,
                Some(Template::OneKeyAsSpoken),
                Some(Template::OneKeyTapPostProcesses),
                Some(Template::SeparateKeys),
            ] {
                for _ in 0..orders {
                    let order = ORDERS[turn % 3];
                    turn += 1;
                    let mut page = Page::new(platform, library);
                    if let Some(template) = template {
                        // One keeps a key that needs another here.
                        let settings = &mut page.settings;
                        if apply_template(settings, &DEFAULTS, template, platform).is_err() {
                            continue;
                        }
                        stored::settle(&mut page.settings, platform, None);
                    }
                    if turn % 2 == 0 {
                        built_up(&mut page, &mut numbers);
                    }
                    let what = format!(
                        "settings of {system:?}, {platform:?} {library:?} {template:?}, {turn}"
                    );
                    along += down_to_rest(&mut page, order, &mut numbers, &what);
                }
            }
        }
    }
    assert!(along > 0, "some went along");
}

/// Keys at random, every third in a profile of its own; only workflows of
/// so many exits as `sizes` says, since a large one takes minutes to go box by
/// box. Each case has numbers of its own, so any part of them can be played.
fn random_keys(cases: Range<usize>, sizes: Range<usize>) {
    let mut played = 0;
    for case in cases {
        let mut numbers = Numbers(0x5eed_0786 + 7919 * case as u64);
        let platform = SYSTEMS[case % 3];
        let library = LIBRARIES[numbers.below(2)];
        let mut page = Page::new(platform, library);
        let base = page.settings.default_values.clone().unwrap();
        page.settings.default_values = Some(random_values(&mut numbers, &base));
        crate::profile_layers::propagate(&mut page.settings);
        stored::settle(&mut page.settings, platform, None);
        if case % 3 == 0 {
            page.settings.profiles.push(crate::profiles::Profile::new(
                "work",
                "work",
                page.settings.default_values.clone().unwrap(),
            ));
            stored::settle(&mut page.settings, platform, None);
            page.scope = Scope::Profile {
                id: "work".to_string(),
            };
        }
        built_up(&mut page, &mut numbers);
        let exits = page.reads().exits.len();
        if !sizes.contains(&exits) {
            continue;
        }
        let what = format!("case {case} on {platform:?} {library:?}, {exits} exits");
        down_to_rest(&mut page, Order::Any, &mut numbers, &what);
        eprintln!("{what}: down to rest and back");
        played += 1;
    }
    assert!(played > 2, "{played} played");
}

#[test]
fn any_workflow_goes_box_by_box_in_any_order_and_comes_back() {
    any_workflow(1);
}

/// The same where every workflow is a complete one.
#[test]
fn any_complete_workflow_goes_box_by_box_and_comes_back() {
    crate::workflow::complete::testing::switched_on(|| any_workflow(1));
}

#[test]
fn random_keys_and_a_profile_of_its_own_go_box_by_box_too() {
    random_keys(0..12, 0..60);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn any_workflow_goes_box_by_box_at_length() {
    any_workflow(6);
}

/// A key the state has a box for already is turned down, and the box that had
/// it stays with all behind it, whichever change brings the key there.
#[test]
fn a_key_given_to_two_boxes_of_a_state_takes_none_of_them_away() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            let way = |from: Value, on: &str, to: Value| {
                json!({ "op": "add_exit", "from": from, "on": on, "keys": "ctrl+alt+f9",
                    "to": to, "steps": [], "like": null })
            };
            let (rest, new) = (json!({ "circle": 0 }), json!({ "new": 0 }));
            page.made(json!({ "op": "several", "edits": [
                way(rest.clone(), "press", new.clone()),
                way(new, "release", rest),
            ] }));
            let before = page.holds();
            let exits = page.reads().exits;
            let start = exits
                .iter()
                .find(|exit| exit.from == 0 && exit.on == "press")
                .unwrap();
            for change in [
                json!({ "op": "set_event", "exit": start.id, "on": "press", "keys": "ctrl+alt+f9" }),
                json!({ "op": "rename_key", "from": start.keys, "to": "ctrl+alt+f9" }),
            ] {
                let refused = page.make(&change);
                assert_eq!(
                    refused.map(|done| done.told),
                    Err("breaks:key-twice".to_string()),
                    "{platform:?} {library:?}: {change}"
                );
                assert_eq!(page.holds(), before);
            }
        }
    }
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn random_keys_go_box_by_box_at_length() {
    random_keys(12..60, 0..120);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn random_keys_with_many_exits_go_box_by_box_at_length() {
    random_keys(0..30, 120..usize::MAX);
}

mod led_to_itself;
mod left_picture;
mod read_again;
