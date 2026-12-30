//! A release many boxes lead to, each with its key down (user, 2026-12-29: who
//! led the release behind a state of their own elsewhere had led it elsewhere
//! for every other box on that key, and with another one taken away no
//! dictation began any more). Who wants another release after one of those boxes
//! leads that box to a new state: the shared one stays to the others as it was.

use std::collections::BTreeSet;

use super::taking_away::{Page, LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::complete::testing::switched_on;
use crate::workflow::run::{step, Event, Held, Position};

const KEY: &str = "ctrl+alt+f9";

/// A state of one's own beside the factory's workflow: [`KEY`] leads there, and
/// the key of a release many boxes share leads from there to rest.
struct Bench {
    page: Page,
    shared: EditableExit,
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

/// How many boxes lead to the state `exit` leaves.
fn boxes_before(page: &Page, exit: &EditableExit) -> u32 {
    let exits = page.reads().exits.into_iter();
    let leads = exits.filter(|one| one.to == exit.from && one.from != exit.from);
    leads.count() as u32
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
        let mut releases = releases.map(|exit| (boxes_before(&page, &exit), exit));
        let (_, shared) = releases
            .find(|(boxes, exit)| *boxes > 1 && exit.to == 0)
            .expect("a release several boxes lead to");
        let keys = shared.keys.clone().unwrap();
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0)),
            adds(new(0), "release", KEY, new(1)),
            adds(new(1), "press", &keys, circle(shared.from)),
        ]}));
        let is_mine = |exit: &EditableExit| exit.keys.as_deref() == Some(KEY);
        let state = find(&page, |exit| exit.on == "release" && is_mine(exit)).to;
        let press = find(&page, |exit| exit.from == state && exit.on == "press");
        let shared = find(&page, |exit| exit.id == shared.id);
        assert_eq!(press.to, shared.from, "{platform:?} {library:?}");
        let boxes = boxes_before(&page, &shared);
        assert!(boxes > 2, "{platform:?} {library:?}: {boxes}");
        Self {
            page,
            shared,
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
        assert_eq!(boxes_before(&bench.page, &release), 1);
        assert_eq!(bench.others(), before);
        bench.ends_as_before();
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
