//! A release many boxes lead to, each with its key down (user, 2026-12-29: who
//! led the release behind a state of their own elsewhere had led it elsewhere
//! for every other box on that key, and with another one taken away no
//! dictation began any more). A change of it for one of those ways alone leaves
//! it to the others as it was.

use std::collections::BTreeSet;

use super::taking_away::{Page, DEFAULTS, LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::testing::switched_on;
use crate::workflow::run::{step, Event, Held, Position};
use crate::workflow::view::view;

const KEY: &str = "ctrl+alt+f9";

/// A state of one's own beside the factory's workflow: [`KEY`] leads there, and
/// the key of a release many boxes share leads from there to rest.
struct Bench {
    page: Page,
    platform: KeyPlatform,
    /// The shared release, and through how many boxes its key goes down.
    shared: EditableExit,
    boxes: u32,
    /// The press in the state of one's own that leads there too.
    press: EditableExit,
}

fn adds(from: Value, on: &str, keys: &str, to: Value) -> Value {
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": [], "like": null })
}

fn circle(circle: u32) -> Value {
    json!({ "circle": circle })
}

fn new(at: u32) -> Value {
    json!({ "new": at })
}

fn asks(page: &Page, platform: KeyPlatform, change: &Value) -> WorkflowForeseen {
    foreseen(&page.settings, &DEFAULTS, change, platform, false, true)
        .unwrap_or_else(|code| panic!("{change}: {code}"))
}

/// Through how many boxes the key of `exit` goes down; 0 for one alone, also
/// where that one can't have another key.
fn pressed_at(page: &Page, platform: KeyPlatform, exit: &EditableExit) -> u32 {
    let other_key = json!({ "op": "change_key", "exits": [exit.id], "keys": "" });
    let said = foreseen(&page.settings, &DEFAULTS, &other_key, platform, false, true);
    said.map_or(0, |said| said.pressed_at)
}

fn find(page: &Page, is: impl Fn(&EditableExit) -> bool) -> EditableExit {
    let mut exits = page.reads().exits.into_iter();
    exits.find(is).expect("no such exit")
}

/// The release out of the state `press` leads to.
fn release_after(page: &Page, press: &EditableExit) -> EditableExit {
    let to = find(page, |exit| exit.id == press.id).to;
    find(page, |exit| exit.from == to && exit.on == "release")
}

impl Bench {
    fn new(platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        let mut page = Page::new(platform, library);
        let releases = page.reads().exits.into_iter();
        let releases = releases.filter(|exit| exit.on == "release" && exit.phase == "idle");
        let mut releases = releases.map(|exit| (pressed_at(&page, platform, &exit), exit));
        let (_, shared) = releases
            .find(|(boxes, exit)| *boxes > 1 && exit.to == 0)
            .expect("a release several boxes lead to");
        let keys = shared.keys.clone().unwrap();
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0)),
            adds(new(0), "release", KEY, new(1)),
            adds(new(1), "press", &keys, circle(0)),
        ]}));
        let is_mine = |exit: &EditableExit| exit.keys.as_deref() == Some(KEY);
        let state = find(&page, |exit| exit.on == "release" && is_mine(exit)).to;
        let press = find(&page, |exit| exit.from == state && exit.on == "press");
        let shared = find(&page, |exit| exit.id == shared.id);
        assert_eq!(press.to, shared.from, "{platform:?} {library:?}");
        let boxes = pressed_at(&page, platform, &shared);
        assert!(boxes > 2, "{platform:?} {library:?}: {boxes}");
        Self {
            page,
            platform,
            shared,
            boxes,
            press,
        }
    }

    fn each(check: impl Fn(Self)) {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                switched_on(|| check(Self::new(platform, library)));
            }
        }
    }

    /// Makes `change`; the workflow stored then is the one that runs, and holds
    /// no state nothing leads to.
    fn made(&mut self, change: Value) -> WorkflowEdited {
        let done = self.page.made(change.clone());
        let reads = self.page.reads();
        assert!(reads.runs, "{change}");
        let mut reached = BTreeSet::from([0]);
        for _ in &reads.exits {
            let from = reads.exits.iter();
            let from = from.filter(|exit| reached.contains(&exit.from));
            let more: Vec<u32> = from.map(|exit| exit.to).collect();
            reached.extend(more);
        }
        let all = reads.exits.iter().flat_map(|exit| [exit.from, exit.to]);
        let lost: Vec<u32> = all.filter(|circle| !reached.contains(circle)).collect();
        assert_eq!(lost, [0; 0], "{change}");
        done
    }

    /// `edit` for the way of the press alone.
    fn only_here(&self, edit: Value) -> Value {
        json!({ "op": "own_state", "ways": [self.press.id], "edit": edit })
    }

    /// Everything but the press and what stands behind it, as it was.
    fn others(&self) -> Vec<EditableExit> {
        let mut exits = self.page.reads().exits;
        let own = find(&self.page, |exit| exit.id == self.press.id).to;
        let is_shared = own == self.shared.from;
        exits.retain(|exit| exit.id != self.press.id && (is_shared || exit.from != own));
        exits
    }

    /// Holds that the shared release still leads every other box to rest.
    fn ends_as_before(&self) {
        let values = self.page.settings.default_values.as_ref().unwrap();
        let workflow = serde_json::to_value(&values.workflow).unwrap();
        let workflow = crate::workflow::Workflow::from_json(&workflow).unwrap();
        let keys = self.shared.keys.as_deref().unwrap();
        let down = Position {
            circle: self.shared.from,
            held: vec![Held::new(keys, 0)],
        };
        let after = step(&workflow, &down, Event::Release(keys), 10).position;
        assert_eq!((after.circle, after.held.len()), (0, 0));
    }

    /// The states of the picture, each by its circle and its number.
    fn drawn(&self) -> Vec<(u32, u32)> {
        let view = view(&self.page.settings, &DEFAULTS, self.platform, false).unwrap();
        let states = view.diagram.states.into_iter();
        states
            .map(|state| (state.circle, state.number.unwrap_or(state.circle)))
            .collect()
    }
}

#[test]
fn another_target_for_one_way_leaves_the_shared_release_to_the_others() {
    Bench::each(|mut bench| {
        let before = bench.others();
        let to_new = json!({ "op": "set_target", "exit": bench.shared.id, "to": new(0) });
        let done = bench.made(bench.only_here(to_new));
        assert_eq!(done.told, Told::Changed);
        assert_eq!(bench.others(), before);
        bench.ends_as_before();
        let release = release_after(&bench.page, &bench.press);
        assert_ne!(release.id, bench.shared.id);
        assert_ne!(release.from, bench.shared.from);
        assert!(![0, bench.shared.from, bench.shared.to].contains(&release.to));
        assert_eq!(release.keys, bench.shared.keys);
        assert_eq!(pressed_at(&bench.page, bench.platform, &release), 0);
        assert_eq!(
            pressed_at(&bench.page, bench.platform, &bench.shared),
            bench.boxes - 1
        );
        // By no number of the shared one on that way.
        let drawn = bench.drawn();
        let numbers = |circle: u32| -> Vec<u32> {
            let of = drawn.iter().filter(|(one, _)| *one == circle);
            of.map(|(_, number)| *number).collect()
        };
        let shared = numbers(bench.shared.from);
        assert!(!shared.is_empty());
        for circle in [release.from, release.to] {
            let own = numbers(circle);
            assert!(!own.is_empty() && own.iter().all(|number| !shared.contains(number)));
        }
    });
}

#[test]
fn a_way_built_straight_on_never_comes_to_the_shared_release() {
    Bench::each(|mut bench| {
        let before = bench.others();
        let keys = bench.shared.keys.clone().unwrap();
        bench.made(json!({ "op": "set_target", "exit": bench.press.id, "to": new(0) }));
        let to = find(&bench.page, |exit| exit.id == bench.press.id).to;
        assert_ne!(to, bench.shared.from);
        bench.made(adds(circle(to), "release", &keys, new(0)));
        let release = release_after(&bench.page, &bench.press);
        assert_eq!(release.from, to);
        assert_eq!(pressed_at(&bench.page, bench.platform, &release), 0);
        assert_eq!(bench.others(), before);
        bench.ends_as_before();
    });
}

#[test]
fn a_release_taken_away_for_one_way_stays_for_the_others() {
    Bench::each(|mut bench| {
        let before = bench.others();
        let gone = json!({ "op": "remove_exit", "exit": bench.shared.id });
        // For all of them, no key leads on from there to rest.
        let states = |change: &Value| -> Vec<u32> {
            let states = asks(&bench.page, bench.platform, change).without_rest;
            states.into_iter().map(|state| state.circle).collect()
        };
        assert!(states(&gone).contains(&bench.shared.from));
        let only_here = bench.only_here(gone);
        assert!(!states(&only_here).contains(&bench.shared.from));
        assert!(!states(&only_here).is_empty());

        bench.made(only_here);
        assert_eq!(bench.others(), before);
        bench.ends_as_before();
        let own = find(&bench.page, |exit| exit.id == bench.press.id).to;
        assert_ne!(own, bench.shared.from);
        assert!(!bench.page.reads().exits.iter().any(|exit| exit.from == own));
    });
}

#[test]
fn a_release_of_its_own_stays_its_own_while_it_does_the_same() {
    Bench::each(|mut bench| {
        let before = bench.others();
        let was = bench.page.reads();
        let done = bench.made(bench.only_here(Value::Null));
        assert_eq!(done.told, Told::Changed);
        let release = release_after(&bench.page, &bench.press);
        assert_ne!(release.from, bench.shared.from);
        assert_eq!((release.to, &release.steps), (0, &bench.shared.steps));
        let holds = |bench: &Bench, when: &str| {
            assert_eq!(release_after(&bench.page, &bench.press), release, "{when}");
            assert_eq!(bench.others(), before, "{when}");
            let drawn = bench.drawn();
            for circle in [release.from, bench.shared.from] {
                assert!(drawn.iter().any(|(one, _)| *one == circle), "{when}");
            }
        };
        holds(&bench, "at once");

        // Written to the file and read again, as at a start.
        let file = serde_json::to_value(&bench.page.settings).unwrap();
        bench.page.settings = serde_json::from_value(file).unwrap();
        stored::settle(&mut bench.page.settings, bench.platform, None);
        holds(&bench, "read again");

        // A change anywhere completes the workflow anew.
        bench.made(json!({ "op": "set_hold_ms", "ms": was.hold_ms + 50 }));
        holds(&bench, "after another change");
    });
}

#[test]
fn a_state_of_its_own_is_one_step_for_undo() {
    Bench::each(|mut bench| {
        let was = bench.page.reads().exits;
        let to_new = json!({ "op": "set_target", "exit": bench.shared.id, "to": new(0) });
        let done = bench.made(bench.only_here(to_new));
        bench.made(done.undo.expect("an undo"));
        assert_eq!(bench.page.reads().exits, was);
    });
}

#[test]
fn what_only_these_ways_lead_to_is_their_own_already() {
    Bench::each(|mut bench| {
        bench.made(bench.only_here(Value::Null));
        let was = bench.page.reads().exits;
        let again = bench.made(bench.only_here(Value::Null));
        assert_eq!(again.told, Told::Unchanged);
        assert_eq!(bench.page.reads().exits, was);

        let start = find(&bench.page, |exit| exit.keys.as_deref() == Some(KEY));
        for (ways, code) in [
            (vec![&bench.shared.id], "own-state-of-rest"),
            (vec![&start.id, &bench.press.id], "own-state-of-several"),
        ] {
            let change = json!({ "op": "own_state", "ways": ways, "edit": null });
            assert_eq!(bench.page.make(&change).unwrap_err(), code);
        }
    });
}

#[test]
fn a_change_for_all_of_them_leaves_a_workflow_that_runs() {
    Bench::each(|mut bench| {
        let was = bench.page.reads().exits;
        let gone = json!({ "op": "remove_exit", "exit": bench.shared.id });
        let done = bench.made(gone);
        bench.made(done.undo.expect("an undo"));
        assert_eq!(bench.page.reads().exits, was);

        let to_new = json!({ "op": "set_target", "exit": bench.shared.id, "to": new(0) });
        bench.made(to_new);
        let release = release_after(&bench.page, &bench.press);
        assert_eq!(release.id, bench.shared.id);
        assert_eq!(release.from, bench.shared.from);
        assert_ne!(release.to, 0);
    });
}

/// Gives each box before each release of `page` several boxes lead to a release
/// of its own, and holds that it does the same and nothing else changed; how
/// many of those releases end a recording.
fn tells_each_apart(page: &Page, platform: KeyPlatform) -> usize {
    let exits = page.reads().exits;
    let releases = exits.iter().filter(|exit| exit.on == "release");
    let mut ends = 0;
    for release in releases.filter(|exit| pressed_at(page, platform, exit) > 1) {
        ends += usize::from(release.end.is_some());
        let ways = exits.iter().filter(|exit| exit.to == release.from);
        for way in ways.filter(|way| way.from != release.from) {
            let what = format!("{platform:?} {} by {}", release.id, way.id);
            let mut page_then = Page::new(platform, KeyboardImplementation::HandyKeys);
            page_then.settings = page.settings.clone();
            page_then.made(json!({ "op": "own_state", "ways": [way.id], "edit": null }));
            let now = page_then.reads();
            assert!(now.runs, "{what}");
            let own = find(&page_then, |exit| exit.id == way.id).to;
            if own == release.from {
                continue;
            }
            let kept = |exit: &&EditableExit| exit.id != way.id && exit.from != own;
            let left: Vec<_> = now.exits.iter().filter(kept).collect();
            let was: Vec<_> = exits.iter().filter(kept).collect();
            assert_eq!(left, was, "{what}");
            let does = |exits: &[EditableExit], circle: u32| -> Vec<_> {
                let out = exits.iter().filter(|exit| exit.from == circle);
                let leads = |to: u32| if to == circle { u32::MAX } else { to };
                out.map(|exit| {
                    let moved = (exit.on.clone(), exit.keys.clone(), exit.ms);
                    let does = (exit.steps.clone(), exit.pieces.clone(), exit.phase.clone());
                    (moved, leads(exit.to), does, exit.end.is_some())
                })
                .collect()
            };
            assert_eq!(does(&now.exits, own), does(&exits, release.from), "{what}");
        }
    }
    ends
}

#[test]
fn any_shared_release_can_be_told_apart_for_any_box_before_it() {
    const OTHER: &str = "ctrl+alt+f8";
    for platform in SYSTEMS {
        switched_on(|| {
            let page = Page::new(platform, KeyboardImplementation::HandyKeys);
            tells_each_apart(&page, platform);
            // A recording the same key holds from two states: an end of its
            // own, and one that stands for an entry of the lists.
            let listed = find(&page, |exit| {
                exit.end.is_some() && exit.on == "press" && exit.phase == "text"
            });
            let ends = json!(["stop_recording", "recognize", "history", "insert"]
                .map(|step| json!({ "do": step })));
            for (steps, like) in [(ends, Value::Null), (listed.steps, json!(listed.id))] {
                let mut page = Page::new(platform, KeyboardImplementation::HandyKeys);
                let starts = |from: Value| {
                    let mut start = adds(from, "press", KEY, new(0));
                    start["steps"] = json!([{ "do": "start_recording" }]);
                    start
                };
                let mut ends = adds(new(0), "release", KEY, circle(0));
                ends["steps"] = steps;
                ends["like"] = like;
                page.made(json!({ "op": "several", "edits": [
                    starts(circle(0)),
                    ends,
                    adds(circle(0), "press", OTHER, new(1)),
                    adds(new(1), "release", OTHER, new(2)),
                    starts(new(2)),
                ]}));
                assert_eq!(tells_each_apart(&page, platform), 1, "{platform:?}");
            }
        });
    }
}
