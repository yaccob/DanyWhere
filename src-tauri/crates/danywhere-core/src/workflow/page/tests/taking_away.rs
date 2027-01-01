//! Taking boxes away as a person does on the page, in any order, until only
//! rest is left (user, 2026-12-27): never refused, only what one doesn't get to
//! from rest any more goes along, as was said before, the picture shows what
//! the file holds after each, and undo gives every state before back.

use std::collections::BTreeSet;
use std::ops::Range;

use super::*;
use crate::settings::{KeyboardImplementation, SystemFacts};
use crate::workflow::happening::happening;
use crate::workflow::runnable::Lacks;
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
    pub(super) fn holds(&self) -> Value {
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
    fn hidden_in(&self, drawn: &BTreeSet<String>) -> BTreeSet<String> {
        let exits = self.reads().exits.into_iter();
        let by_key = exits.filter(|exit| exit.on != "command");
        let ids = by_key.map(|exit| exit.id);
        ids.filter(|id| !drawn.contains(id)).collect()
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

    /// Whether the picture says of a box that it waits for one in `circle`.
    fn waits_for_one_in(&self, circle: u32) -> bool {
        let view = view(&self.settings, &self.scope, self.platform, false).unwrap();
        let mut lacks = view.not_running.iter().flat_map(|one| &one.lacks);
        lacks.any(|lacks| match lacks {
            Lacks::Release { state, .. }
            | Lacks::EndOfRecording { state, .. }
            | Lacks::WayToRest { state } => *state == circle,
            Lacks::DownAtRest { .. }
            | Lacks::Step { .. }
            | Lacks::NotCarriedOut { .. }
            | Lacks::KeyNotSent { .. }
            | Lacks::Fault { .. }
            | Lacks::NeverHappens
            | Lacks::NobodyComes => false,
        })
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
        assert!(page.waits_for_one_in(into.to));
        // Taken back, it is as it was; and once more on to the front.
        page.made(done.undo.unwrap());
        assert_eq!(page.holds(), branch);
        page.remove(&back.id).unwrap();
        page.remove(&into.id).unwrap();
        assert_eq!(page.holds(), whole);
        assert!(!page.waits_for_one_in(into.to));
    });
}

/// Two keys lead into one state, which waits for either to go up. One of them
/// changed, the release of the old one stands there still with its actions, though
/// it can't come any more; what is deleted beside it then takes along only what
/// could come until then, as was said before.
#[test]
fn a_deletion_takes_no_release_along_that_didnt_come_before() {
    each(|mut page| {
        let way = |from: Value, on: &str, keys: &str, to: Value, steps: Value| {
            json!({ "op": "add_exit", "from": from, "on": on, "keys": keys,
                    "to": to, "steps": steps, "like": null })
        };
        let (rest, both) = (json!({ "circle": 0 }), json!({ "new": 0 }));
        let passes = json!([{ "do": "pass_key", "key": "ctrl+f7" }]);
        page.made(json!({ "op": "several", "edits": [
            way(rest.clone(), "press", "ctrl+f6", both.clone(), json!([])),
            way(rest.clone(), "press", "ctrl+f7", both.clone(), json!([])),
            way(both.clone(), "release", "ctrl+f6", rest.clone(), json!([])),
            way(both, "release", "ctrl+f7", rest, passes),
        ] }));
        let (first, second) = (page.press(0, "ctrl+f6"), page.press(0, "ctrl+f7"));
        let state = first.to;
        let releases = |page: &Page| -> Vec<EditableExit> {
            let mut exits = page.reads().exits;
            exits.retain(|exit| exit.from == state && exit.on == "release");
            exits
        };
        let [gone, stays] = &releases(&page)[..] else {
            panic!("setup: two releases");
        };
        page.made(
            json!({ "op": "set_event", "exit": second.id, "on": "press", "keys": "ctrl+f8" }),
        );
        let (before, exits) = (page.holds(), page.reads().exits.len());
        let remove = json!({ "op": "remove_exit", "exit": first.id });
        let said = tried(&page.settings, &page.scope, &remove, page.platform);
        let mut along = said.unwrap();
        along.sort();
        let mut both = [first.id, gone.id.clone()];
        both.sort();
        assert_eq!(along, both, "said before");
        let undo = page.made(remove).undo.unwrap();
        let [left] = &releases(&page)[..] else {
            panic!("one release stays");
        };
        assert!(left == stays, "with its actions: {left:?}");
        assert_eq!(page.reads().exits.len(), exits - 2);
        page.made(undo);
        assert_eq!(page.holds(), before);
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
        assert!(page.waits_for_one_in(state));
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
        assert!(page.reads().runs && page.waits_for_one_in(dead));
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
        assert!(!page.waits_for_one_in(dead));
    });
}

/// Which box goes next.
#[derive(Clone, Copy, Debug)]
enum Order {
    FromBehind,
    FromTheFront,
    Any,
}

/// The states one gets to from rest by `exits`.
pub(super) fn reached_by(exits: &[EditableExit]) -> BTreeSet<u32> {
    let mut reached = BTreeSet::from([0]);
    loop {
        let from = exits.iter().filter(|exit| reached.contains(&exit.from));
        let to: Vec<u32> = from.map(|exit| exit.to).collect();
        let before = reached.len();
        reached.extend(to);
        if reached.len() == before {
            return reached;
        }
    }
}

/// Takes every exit of `page` away in `order`, one at a time, and back again.
fn down_to_rest(page: &mut Page, order: Order, numbers: &mut Numbers, what: &str) {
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
    loop {
        let WorkflowEditing { exits, circles, .. } = page.reads();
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
        let (before, workflow) = (page.holds(), page.workflow());
        let edit = json!({ "op": "remove_exit", "exit": exit.id });
        let said = tried(&page.settings, &page.scope, &edit, page.platform);
        let done = page
            .remove(&exit.id)
            .unwrap_or_else(|code| panic!("{what}: refused with {code}"));
        let now = page.reads();
        let ids = |exits: Vec<EditableExit>| -> Vec<String> {
            exits.into_iter().map(|one| one.id).collect()
        };
        let mut gone = ids(exits.clone());
        let mut others = exits;
        others.remove(at);
        // A release or a hold time goes where it came before and comes no more, and
        // all behind it.
        let comes = happening(&workflow).expect("few places");
        let still = happening(&page.workflow()).expect("few places");
        others.retain(|other| {
            let waits = ["release", "time"].contains(&other.on.as_str());
            !waits || !comes.contains(&other.id) || still.contains(&other.id)
        });
        let reached = reached_by(&others);
        others.retain(|other| reached.contains(&other.from));
        let others = ids(others);
        assert_eq!(ids(now.exits), others, "{what}");
        let left: Vec<u32> = circles
            .into_iter()
            .filter(|at| reached.contains(at))
            .collect();
        gone.retain(|id| !others.contains(id));
        assert_eq!(said, Ok(gone), "{what}: said before");
        assert_eq!(BTreeSet::from_iter(now.circles), BTreeSet::from_iter(left));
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
/// further, in `orders` of the three orders each; only one in `every` of them.
fn any_workflow(orders: usize, every: usize) {
    const ORDERS: [Order; 3] = [Order::FromBehind, Order::FromTheFront, Order::Any];
    let mut numbers = Numbers(0x5eed_2026_1227);
    let mut turn = 0;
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
                    if turn % every != 0 {
                        continue;
                    }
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
                    let what = format!("{platform:?} {library:?} {template:?}, {turn}");
                    down_to_rest(&mut page, order, &mut numbers, &what);
                }
            }
        }
    }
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
    any_workflow(1, 7);
}

#[test]
fn random_keys_and_a_profile_of_its_own_go_box_by_box_too() {
    random_keys(0..12, 0..60);
}

#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn any_workflow_goes_box_by_box_at_length() {
    any_workflow(6, 1);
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
            let on_it = |exit: &&EditableExit| exit.keys.as_deref() == Some("ctrl+alt+f9");
            let has_it = exits.iter().find(|exit| exit.from == 0 && on_it(exit));
            let there = format!("key-in-state:{}", has_it.unwrap().id);
            for change in [
                json!({ "op": "set_event", "exit": start.id, "on": "press", "keys": "ctrl+alt+f9" }),
                json!({ "op": "rename_key", "from": start.keys, "to": "ctrl+alt+f9" }),
            ] {
                let refused = page.make(&change);
                assert_eq!(
                    refused.map(|done| done.told),
                    Err(there.clone()),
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

mod read_again;
