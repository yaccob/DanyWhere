//! A press that is there becomes a tap: it keeps its entry of the file, does
//! nothing and leads to a new state, and the release there does what the press
//! did and leads where it led. What the page hands over for it stands in a table
//! its own tests read too (`src/components/settings/workflow/tapInstead.test.tsx`);
//! and then the same at every box of a new installation's workflow and of each
//! template, as on every system.

use super::release_instead::{boxes, on_each_system, presses, workflows, Boxes};
use super::taking_away::{Page, DEFAULTS, SYSTEMS};
use super::*;
use crate::settings::KeyboardImplementation;
use crate::workflow::runnable::{Lacks, NotRunning};
use crate::workflow::view::{view, END_NOT_ON_LINUX};

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    before: Vec<Value>,
    edit: Value,
    after: Vec<Value>,
}

fn stopped(page: &Page, platform: KeyPlatform) -> Vec<NotRunning> {
    let view = view(&page.settings, &DEFAULTS, platform, false).unwrap();
    view.not_running
}

fn is_unheard(lacks: &Lacks) -> bool {
    matches!(lacks, Lacks::Fault { code, .. } if code == END_NOT_ON_LINUX)
}

/// A page on `platform` whose workflow is made of `exits` alone, as a person
/// adds them one after the other.
fn holding(exits: &[Value], platform: KeyPlatform) -> Page {
    let mut page = Page::new(platform, KeyboardImplementation::HandyKeys);
    let ids = boxes(&page).into_keys();
    let gone: Vec<Value> = ids
        .map(|id| json!({ "op": "remove_exit", "exit": id }))
        .collect();
    page.made(json!({ "op": "several", "edits": gone }));
    let state = |of: &Value| match of.as_u64() {
        Some(0) => json!({ "circle": 0 }),
        new => json!({ "new": new }),
    };
    let last = exits.iter().filter_map(|exit| exit["from"].as_u64()).max();
    let mut edits: Vec<Value> = (1..=last.unwrap())
        .map(|new| json!({ "op": "set_circle_name", "circle": { "new": new }, "name": null }))
        .collect();
    for exit in exits {
        let steps = exit.get("steps").cloned().unwrap_or(json!([]));
        let mut keys = vec![exit["keys"].clone()];
        keys.extend(exit["more_keys"].as_array().into_iter().flatten().cloned());
        edits.extend([
            json!({ "op": "add_exit", "from": state(&exit["from"]), "on": exit["on"],
                    "keys": keys[0], "to": state(&exit["to"]), "steps": steps }),
            json!({ "op": "set_keys", "keys": keys }),
            json!({ "op": "set_pieces_of_end", "exit": exit["id"], "pieces": exit["pieces"] }),
        ]);
    }
    page.made(json!({ "op": "several", "edits": edits }));
    page
}

#[test]
fn what_the_page_hands_over_makes_a_tap_that_runs_and_changes_no_other_box() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("tap_instead_cases.json")).unwrap();
    for platform in SYSTEMS {
        for case in &cases {
            let what = format!("{} on {platform:?}", case.name);
            let mut now = holding(&case.before, platform);
            let was = now.holds();
            let done = now.made(case.edit.clone());
            assert_eq!(
                boxes(&now),
                boxes(&holding(&case.after, platform)),
                "{what}"
            );
            // The diagram says the rule for the pieces where the actions are.
            let view = view(&now.settings, &DEFAULTS, platform, false).unwrap();
            assert_eq!(view.exit_pieces.len(), 1, "{what}");
            // On Linux no end is heard on a key that starts nothing, tapped or not.
            let mut stopped = stopped(&now, platform);
            stopped.retain(|one| !one.lacks.iter().all(is_unheard));
            assert_eq!(stopped, [], "{what}");
            now.made(done.undo.unwrap());
            assert_eq!(now.holds(), was, "{what}");
        }
    }
}

/// The change the page makes of `press`, all of whose keys are `press`'s own.
fn tapped(press: &EditableExit) -> Value {
    let pressed = json!({ "new": 0 });
    json!({ "op": "several", "edits": [
        { "op": "add_exit", "from": pressed, "on": "release", "keys": press.keys,
          "to": { "circle": press.to }, "steps": press.steps, "like": press.id },
        { "op": "set_steps_of_end", "exit": press.id, "steps": [] },
        { "op": "set_pieces_of_end", "exit": press.id, "pieces": null },
        { "op": "set_target", "exit": press.id, "to": pressed },
        { "op": "set_event", "exit": press.id, "on": "press", "keys": press.keys },
    ] })
}

/// Each press whose key is let go of by one box behind it, led to where that
/// one leads, which is how a person draws it, and then made a tap.
#[test]
fn at_every_box_the_release_stands_for_the_entry_the_press_stood_for_and_runs() {
    on_each_system(|platform| {
        let (mut of_an_entry, mut running) = (0, 0);
        for (what, page) in workflows(platform, KeyboardImplementation::HandyKeys) {
            for press in presses(&boxes(&page)) {
                let drawn = boxes(&page);
                let behind = drawn.values().find(|one| {
                    one.from == press.to && one.on == "release" && one.keys == press.keys
                });
                let Some(behind) = behind else { continue };
                let what = format!("{what}, {} on {:?}", press.id, press.keys);
                let mut now = page.copy();
                now.made(json!({ "op": "set_target", "exit": press.id,
                                     "to": { "circle": behind.to } }));
                let was = boxes(&now);
                let its = was[&press.id].clone();
                let whole = now.holds();
                // What it lacks where the other way out of the state behind
                // brought it a recording is no matter of the tap.
                let lacking = |id: &str, stopped: &[NotRunning]| -> usize {
                    let its = stopped.iter().filter(|one| one.id == id);
                    let lacks = its.flat_map(|one| &one.lacks);
                    lacks
                        .filter(|one| {
                            !matches!(one, Lacks::Release { .. } | Lacks::DownAtRest { .. })
                        })
                        .count()
                };
                let runs = lacking(&press.id, &stopped(&now, platform)) == 0;
                let done = now.made(tapped(&its));
                let mut is = boxes(&now);
                let pressed = is.remove(&press.id).unwrap();
                assert_eq!(
                    (&pressed.steps, &pressed.pieces, &pressed.on),
                    (&json!([]), &Value::Null, &its.on),
                    "{what}"
                );
                assert_eq!(pressed.entry, None, "{what}");
                let new = |id: &&String| !was.contains_key(*id);
                let id = is.keys().find(new).cloned().unwrap();
                let release = is.remove(&id).unwrap();
                assert_eq!(
                    (release.from, &*release.on, release.to, &release.keys),
                    (pressed.to, "release", its.to, &its.keys),
                    "{what}"
                );
                assert_eq!(
                    (&release.steps, &release.pieces, &release.entry),
                    (&its.steps, &its.pieces, &its.entry),
                    "{what}"
                );
                of_an_entry += usize::from(release.entry.is_some());
                let others: Boxes = was.into_iter().filter(|(id, _)| *id != press.id).collect();
                assert_eq!(is, others, "{what}");
                let mut stopped = stopped(&now, platform);
                stopped.retain(|one| one.id == press.id || one.id == id);
                // Another key that may be down there already still needs a
                // release of its own, as in any new state.
                let lacks = stopped.iter().flat_map(|one| &one.lacks);
                let own = lacks.filter(|one| match one {
                    Lacks::Release { keys, .. } => keys.contains(its.keys.as_ref().unwrap()),
                    _ => true,
                });
                if runs {
                    assert_eq!(own.count(), 0, "{what}: {stopped:?}");
                    running += usize::from(stopped.is_empty());
                }
                now.made(done.undo.unwrap());
                assert_eq!(now.holds(), whole, "{what}");
            }
        }
        assert!(of_an_entry > 0 && running > 0, "{platform:?}");
    });
}
