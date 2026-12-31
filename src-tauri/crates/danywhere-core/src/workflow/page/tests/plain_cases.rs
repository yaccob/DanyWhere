//! Places where the plain editor goes otherwise than usual, each on one small
//! workflow drawn by hand beside the factory's (user, 2026-12-29: which test
//! makes sense, and why).

use std::collections::BTreeSet;

use super::taking_away::{Page, LIBRARIES, SYSTEMS};
use super::*;
use crate::workflow::complete::as_it_runs;
use crate::workflow::diagram::WorkflowState;
use crate::workflow::evaluator::Evaluator;
use crate::workflow::kept;
use crate::workflow::keys_at::StatePhase;
use crate::workflow::tests::by_way::taps_in;
use crate::workflow::view::{view, WorkflowView};

const KEY: &str = "ctrl+alt+f7";
const OTHER: &str = "ctrl+alt+f8";
const ELSEWHERE: &str = "ctrl+alt+f9";
const NEW: &str = "ctrl+alt+f10";
const STARTS: [&str; 1] = ["start_recording"];
const ENDS: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];

fn steps(steps: &[&str]) -> Value {
    steps.iter().map(|step| json!({ "do": step })).collect()
}

fn adds(from: Value, on: &str, keys: &str, to: Value, does: &[&str]) -> Value {
    json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
        "steps": steps(does), "like": null })
}

fn circle(circle: u32) -> Value {
    json!({ "circle": circle })
}

fn new(nr: u32) -> Value {
    json!({ "new": nr })
}

fn leads(exit: &EditableExit, to: u32) -> Value {
    json!({ "op": "set_target", "exit": exit.id, "to": circle(to) })
}

/// Runs `check` on every system with every library, with a workflow that was
/// changed once already: a state on [`ELSEWHERE`] and the way back.
fn each(check: impl Fn(Page, KeyPlatform, &str)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            page.made(json!({ "op": "several", "edits": [
                adds(circle(0), "press", ELSEWHERE, new(0), &[]),
                adds(new(0), "release", ELSEWHERE, circle(0), &[]),
            ]}));
            check(page, platform, &format!("{platform:?} {library:?}"));
        }
    }
}

fn found(page: &Page, from: u32, on: &str, keys: &str) -> EditableExit {
    let mut exits = page.reads().exits.into_iter();
    let is = |exit: &EditableExit| {
        exit.from == from && exit.on == on && exit.keys.as_deref() == Some(keys)
    };
    let exit = exits.find(is);
    exit.unwrap_or_else(|| panic!("{on} {keys} in {from}"))
}

/// Every box, in no order.
fn boxes(page: &Page) -> Vec<EditableExit> {
    let mut exits = page.reads().exits;
    exits.sort_by(|a, b| a.id.cmp(&b.id));
    exits
}

fn shown(page: &Page, platform: KeyPlatform) -> WorkflowView {
    view(&page.settings, &Scope::Defaults, platform, false).unwrap()
}

/// The file as DanyWhere reads it at its next start; it isn't written anew.
fn starts_again(page: &mut Page, platform: KeyPlatform, name: &str) {
    let file = serde_json::to_value(&page.settings).unwrap();
    page.settings = serde_json::from_value(file.clone()).unwrap();
    stored::settle(&mut page.settings, platform, None);
    let after = serde_json::to_value(&page.settings).unwrap();
    let of = |file: &Value| file["default_values"]["workflow"].clone();
    assert!(of(&after) == of(&file), "{name}: the workflow stays");
    let fields = file.as_object().unwrap().iter();
    let other: Vec<&String> = fields
        .filter(|(field, value)| after[field.as_str()] != **value)
        .map(|(field, _)| field)
        .collect();
    assert_eq!(other, Vec::<&String>::new(), "{name}: the file stays");
    assert!(page.reads().runs, "{name}: it is what runs");
}

/// A state nothing leads to any more stays in the file with its boxes, so no new
/// state gets its number: they would come to life there.
#[test]
fn a_new_state_gets_the_number_of_none_in_the_file() {
    each(|mut page, _, name| {
        page.made(adds(circle(0), "press", KEY, new(0), &STARTS));
        let press = found(&page, 0, "press", KEY);
        page.made(adds(circle(press.to), "release", KEY, circle(0), &ENDS));
        let ids = |page: &Page| -> Vec<String> {
            let boxes = boxes(page).into_iter();
            boxes.map(|exit| exit.id).collect()
        };
        let mut left = ids(&page);
        left.retain(|id| *id != press.id);
        page.remove(&press.id).unwrap();
        assert_eq!(ids(&page), left, "{name}: that box alone went");

        page.made(adds(circle(0), "press", OTHER, new(0), &STARTS));
        let next = found(&page, 0, "press", OTHER);
        assert_ne!(next.to, press.to, "{name}: another number");
        let of_it = boxes(&page).into_iter();
        let of_it: Vec<_> = of_it.filter(|exit| exit.from == next.to).collect();
        assert_eq!(of_it, [], "{name}");
    });
}

/// A box that can never happen stands in the file and in the picture, which
/// says so: a change somewhere else has to leave it, letter for letter.
#[test]
fn a_box_that_never_happens_stays_through_a_change_elsewhere() {
    each(|mut page, platform, name| {
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "release", KEY, circle(0), &ENDS),
        ]}));
        let state = found(&page, 0, "press", KEY).to;
        // The key is down there, so it can't be pressed.
        let hidden = json!({ "id": "x900", "from": state, "on": "press",
            "keys": KEY, "steps": steps(&ENDS), "to": 0 });
        let exits = |page: &mut Page| -> Vec<Value> {
            let values = page.settings.default_values.as_mut().unwrap();
            let exits = &values.workflow.as_ref().unwrap()["exits"];
            exits.as_array().unwrap().clone()
        };
        let values = page.settings.default_values.as_mut().unwrap();
        // The file has the workflow in use twice, and a load brings the second
        // one in line with the layer's.
        let twice = [values.workflow.as_mut(), page.settings.workflow.as_mut()];
        for stored in twice {
            let exits = stored.unwrap()["exits"].as_array_mut().unwrap();
            exits.push(hidden.clone());
        }
        starts_again(&mut page, platform, name);
        let never = boxes_not_running(&page, platform);
        assert!(never.contains(&"x900".to_string()), "{name}: {never:?}");
        let before = exits(&mut page);

        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", OTHER, new(0), &STARTS),
            adds(new(0), "release", OTHER, circle(0), &ENDS),
        ]}));
        let after = exits(&mut page);
        assert!(after.contains(&hidden), "{name}: it stays as it was");
        for exit in &before {
            assert!(after.contains(exit), "{name}: {exit}");
        }
    });
}

/// Led to rest, an end shares the state in which its key is waited for with
/// the ordinary dictations; led back, it has to leave that one to them (found
/// on 2026-12-29: an ordinary dictation then ended where this one leads).
#[test]
fn an_end_led_to_rest_and_back_leaves_every_box_as_it_was() {
    each(|mut page, _, name| {
        let of_all = page.reads().exits.into_iter();
        let mut releases = of_all.filter(|exit| exit.on == "release" && exit.phase == "idle");
        let shared = releases.find(|exit| exit.to == 0 && exit.keys.as_deref() != Some(ELSEWHERE));
        let end = shared.expect("a key ends and is waited for").keys.unwrap();
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &[]),
            adds(new(0), "release", KEY, new(1), &[]),
            adds(new(1), "press", OTHER, new(2), &STARTS),
            adds(new(2), "release", OTHER, new(3), &[]),
            adds(new(3), "press", &end, new(1), &ENDS),
            adds(new(1), "press", KEY, new(4), &[]),
            adds(new(4), "release", KEY, circle(0), &[]),
        ]}));
        let held = found(&page, 0, "press", KEY).to;
        let on = found(&page, held, "release", KEY).to;
        let recording = found(&page, on, "press", OTHER).to;
        let free = found(&page, recording, "release", OTHER).to;
        let ends = found(&page, free, "press", &end);
        assert_eq!(ends.to, on, "{name}");
        let was = boxes(&page);

        page.made(leads(&ends, 0));
        let to_rest = found(&page, free, "press", &end);
        assert_eq!((&to_rest.id, to_rest.to), (&ends.id, 0), "{name}");
        for exit in was.iter().filter(|exit| exit.id != ends.id) {
            assert!(boxes(&page).contains(exit), "{name}, to rest: {exit:?}");
        }
        page.made(leads(&to_rest, on));
        assert_eq!(boxes(&page), was, "{name}: and back");
    });
}

/// What the page is told doesn't run: each place with its box, and what it
/// lacks there.
fn not_running(page: &Page, platform: KeyPlatform) -> Vec<(String, Value)> {
    let told = serde_json::to_value(shown(page, platform)).unwrap();
    let all = told["not_running"].as_array().expect("the page is told");
    all.iter()
        .map(|one| {
            (
                one["id"].as_str().unwrap().to_string(),
                one["lacks"].clone(),
            )
        })
        .collect()
}

/// [`not_running`] with the state each doesn't run in and what is recorded
/// there, by the box. The picture shows each of these places, once.
fn places_not_running(page: &Page, platform: KeyPlatform) -> Vec<(Place, Value)> {
    let view = shown(page, platform);
    let told = view.not_running.iter().map(|one| {
        let is = |state: &&WorkflowState| {
            (state.circle, state.phase, &state.held) == (one.state, one.phase, &one.down)
        };
        let states = view.diagram.states.iter();
        assert_eq!(states.filter(is).count(), 1, "{one:?}");
        let lacks = serde_json::to_value(&one.lacks).unwrap();
        ((one.id.clone(), one.state, one.phase), lacks)
    });
    let mut told: Vec<_> = told.collect();
    told.sort_by_key(|((id, state, phase), _)| (id.clone(), *state, *phase as u8));
    told
}

/// A box, the state it leaves and what is recorded there.
type Place = (String, u32, StatePhase);

/// The boxes the taps of `keys` take from rest, as the app runs the workflow,
/// and the state they lead to.
fn taps(page: &Page, platform: KeyPlatform, keys: &[&str]) -> (Vec<String>, u32) {
    let values = page.settings.default_values.as_ref().unwrap();
    let library = page.settings.keyboard_implementation;
    let kept = kept::make(values, 300, platform, library);
    let whole = as_it_runs(&kept.made.workflow);
    let evaluator = Evaluator::of(&whole).where_they_run(kept.runnable.clone());
    let (taken, place) = taps_in(&evaluator, keys);
    (taken, place.state)
}

/// The boxes among them, each once.
fn boxes_not_running(page: &Page, platform: KeyPlatform) -> Vec<String> {
    let all = not_running(page, platform).into_iter();
    let mut ids: Vec<String> = all.map(|(id, _)| id).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Its last end deleted, a state keeps the press that leads into it, which is
/// told to lack the end; and since loading checks more strictly than a change
/// does, and what it refuses is replaced by the key lists without a word, the
/// file has to come through a restart as it is.
#[test]
fn a_state_whose_last_end_is_deleted_stays_and_only_its_way_stops() {
    each(|mut page, platform, name| {
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "release", KEY, circle(0), &ENDS),
        ]}));
        assert_eq!(not_running(&page, platform), [], "{name}: drawn whole");
        let press = found(&page, 0, "press", KEY);
        let end = found(&page, press.to, "release", KEY);
        let mut was = boxes(&page);
        was.retain(|exit| exit.id != end.id);

        page.remove(&end.id).unwrap();
        let lacks = json!([{ "kind": "end-of-recording", "state": press.to, "keys": [KEY] }]);
        for time in ["deleted", "started anew"] {
            assert_eq!(boxes(&page), was, "{name}, {time}");
            let told = not_running(&page, platform);
            assert_eq!(told, [(press.id.clone(), lacks.clone())], "{name}, {time}");
            starts_again(&mut page, platform, name);
        }
    });
}

/// One release many dictations end by, deleted by one click: it stops them
/// all, none of them touched, and each is told to lack this one release. One of
/// them led to a new state, where nothing is drawn yet, stops alone.
#[test]
fn a_shared_release_deleted_stops_what_leads_to_it_and_nothing_else_changes() {
    each(|mut page, platform, name| {
        let was = boxes(&page);
        let into = |state: u32| was.iter().filter(move |exit| exit.to == state);
        let shared = was.iter().find(|exit| {
            exit.on == "release" && exit.phase == "idle" && into(exit.from).count() > 1
        });
        let shared = shared.expect("a release several boxes lead to").clone();
        let ways: Vec<&str> = into(shared.from).map(|exit| exit.id.as_str()).collect();
        // A command comes with the key held where it leaves, which may be
        // another combination on the same main key.
        let main = |keys: &str| keys.rsplit('+').next().map(str::to_string);
        let of_shared = shared.keys.as_deref().and_then(main);
        let keys_at = page.reads().keys_at;
        let left_down = |way: &EditableExit| -> Option<String> {
            if way.on != "command" {
                return shared.keys.clone();
            }
            let mut at = keys_at.iter().filter(|at| at.circle == way.from);
            let mut down = at.next()?.down.iter().filter(|key| key.always);
            let held = down.find(|key| main(&key.keys) == of_shared)?;
            Some(held.keys.clone())
        };
        let gone = json!({ "op": "remove_exit", "exit": shared.id });

        let done = page.made(gone);
        let mut less = was.clone();
        less.retain(|exit| exit.id != shared.id);
        assert_eq!(boxes(&page), less, "{name}: only it is gone");
        let told = not_running(&page, platform);
        for way in into(shared.from) {
            let keys = left_down(way);
            let lacks = json!([{ "kind": "release", "keys": [keys], "state": shared.from }]);
            let of_it = told.iter().find(|(id, _)| *id == way.id);
            let of_it = of_it.map(|(_, lacks)| lacks);
            assert_eq!(of_it, Some(&lacks), "{name}: {}", way.id);
        }
        page.made(done.undo.expect("an undo"));
        assert_eq!(boxes(&page), was, "{name}");
        assert_eq!(not_running(&page, platform), [], "{name}");

        page.made(json!({ "op": "set_target", "exit": ways[0], "to": new(0) }));
        let stopped = boxes_not_running(&page, platform);
        assert!(
            stopped.iter().any(|id| id == ways[0]),
            "{name}: {stopped:?}"
        );
        for way in &ways[1..] {
            assert!(!stopped.iter().any(|id| id == way), "{name}: {way}");
        }
    });
}

/// Two keys start into one state, and one of them ends there as well: another
/// key for the other start is that box's alone. The releases stay as drawn, so
/// the new key's is missing, and the way waits for it to be drawn.
#[test]
fn another_key_for_a_box_changes_that_box_alone() {
    each(|mut page, platform, name| {
        // Linux takes no end on a key that starts nothing any more.
        if platform == KeyPlatform::Linux {
            return;
        }
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "release", KEY, circle(0), &ENDS),
            adds(circle(0), "press", OTHER, new(0), &STARTS),
            adds(new(0), "release", OTHER, circle(0), &ENDS),
        ]}));
        assert_eq!(not_running(&page, platform), [], "{name}: drawn whole");
        let press = found(&page, 0, "press", OTHER);
        let was = boxes(&page);

        page.made(json!({ "op": "change_key", "exits": [press.id], "keys": NEW }));
        let of_it = found(&page, 0, "press", NEW);
        assert_eq!((&of_it.id, of_it.to), (&press.id, press.to), "{name}");
        let mut others = was.clone();
        others.retain(|exit| exit.id != press.id);
        let mut now = boxes(&page);
        now.retain(|exit| exit.id != press.id);
        assert_eq!(now, others, "{name}: nothing goes along");
        let told = not_running(&page, platform);
        let told = told.iter().find(|(id, _)| *id == press.id);
        let lacks = json!([{ "kind": "release", "keys": [NEW], "state": press.to }]);
        assert_eq!(told.map(|(_, lacks)| lacks), Some(&lacks), "{name}");
        let kept = found(&page, 0, "press", KEY).id;
        assert!(
            !boxes_not_running(&page, platform).contains(&kept),
            "{name}"
        );
    });
}

/// Another key for a press leaves its old release where it stands, in the
/// picture as well, where it says that it doesn't run. The same key given to it
/// there is all it takes: the way runs again, with what the release does (user,
/// 2026-12-29).
#[test]
fn the_old_release_stays_in_the_picture_until_it_gets_the_new_key() {
    each(|mut page, platform, name| {
        // Linux takes no end on a key that starts nothing any more.
        if platform == KeyPlatform::Linux {
            return;
        }
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "release", KEY, circle(0), &ENDS),
        ]}));
        let press = found(&page, 0, "press", KEY);
        let release = found(&page, press.to, "release", KEY);
        let drawn = |page: &Page| -> BTreeSet<Option<String>> {
            let ways = shown(page, platform).diagram.transitions.into_iter();
            ways.map(|way| way.exit).collect()
        };
        let (was, picture) = (boxes(&page), drawn(&page));

        page.made(json!({ "op": "change_key", "exits": [press.id], "keys": NEW }));
        assert_eq!(drawn(&page), picture, "{name}: every box is still there");
        let told = not_running(&page, platform);
        let of_it = told.iter().find(|(id, _)| *id == release.id);
        let never = json!([{ "kind": "never-happens" }]);
        assert_eq!(of_it.map(|(_, lacks)| lacks), Some(&never), "{name}");
        assert_eq!(told.len(), 2, "{name}: it and the press");

        // What the press says is all its button changes, and one undo is all
        // it takes to have the file as it was.
        let mut others = shown(&page, platform).other_keys.into_iter();
        let other = others.find(|one| one.id == press.id).unwrap();
        assert_eq!(other.all, std::slice::from_ref(&release.id), "{name}");
        let was_stored = page.holds();
        let button = json!({ "op": "rename_key", "from": other.keys[0], "to": NEW });
        let done = page.made(button.clone());
        assert_eq!(not_running(&page, platform), [], "{name}: it runs again");
        page.made(done.undo.expect("an undo"));
        assert_eq!(page.holds(), was_stored, "{name}: as it was");
        page.made(button);
        assert_eq!(drawn(&page), picture, "{name}");
        let mut only_keys = was;
        for exit in &mut only_keys {
            if [&press.id, &release.id].contains(&&exit.id) {
                exit.keys = Some(NEW.to_string());
            }
        }
        assert_eq!(boxes(&page), only_keys, "{name}: nothing else is another");
    });
}

/// The lists of keys give a state an entry for each key it ignores, which no
/// picture shows. A box somebody draws on that key takes its place, so nobody
/// is refused for what he can't see; a box that does something stays.
#[test]
fn a_box_drawn_on_a_key_its_state_ignores_takes_that_entry_s_place() {
    each(|mut page, _, name| {
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "release", KEY, circle(0), &ENDS),
        ]}));
        let state = found(&page, 0, "press", KEY).to;
        page.made(adds(circle(state), "press", OTHER, circle(state), &[]));
        let ignored = found(&page, state, "press", OTHER);
        let was = boxes(&page);

        let done = page.made(adds(circle(state), "press", OTHER, new(0), &[]));
        let mine = found(&page, state, "press", OTHER);
        assert_ne!((&mine.id, mine.to), (&ignored.id, state), "{name}");
        let but = |boxes: &[EditableExit], id: &str| -> Vec<EditableExit> {
            let others = boxes.iter().filter(|exit| exit.id != id);
            others.cloned().collect()
        };
        let now = but(&boxes(&page), &mine.id);
        assert_eq!(now, but(&was, &ignored.id), "{name}: that entry alone");
        let again = page.make(&adds(circle(state), "press", OTHER, circle(0), &[]));
        let there = format!("key-in-state:{}", mine.id);
        assert_eq!(again.err(), Some(there), "{name}");

        page.made(done.undo.expect("an undo"));
        assert_eq!(boxes(&page), was, "{name}: undone");
    });
}

/// The one place where the program looked for a target by itself (found by the
/// user on 2026-12-29): without the action that ends the recording, the box
/// takes it along to where nothing records. It leads where it led. The state
/// there is drawn once more, with the recording, and only there its boxes are
/// told that it would go on; without one they run as they did.
#[test]
fn an_end_without_its_action_keeps_its_target_and_doesnt_run() {
    each(|mut page, platform, name| {
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &[]),
            adds(new(0), "release", KEY, new(1), &[]),
            adds(new(1), "press", OTHER, new(2), &STARTS),
            adds(new(2), "release", OTHER, new(1), &ENDS),
            adds(new(1), "press", KEY, new(3), &[]),
            adds(new(3), "release", KEY, circle(0), &[]),
        ]}));
        assert_eq!(not_running(&page, platform), [], "{name}: drawn whole");
        let held = found(&page, 0, "press", KEY).to;
        let on = found(&page, held, "release", KEY).to;
        let start = found(&page, on, "press", OTHER);
        let end = found(&page, start.to, "release", OTHER);
        let was = boxes(&page);

        page.made(json!({ "op": "set_steps_of_end", "exit": end.id, "steps": [] }));
        let less = found(&page, start.to, "release", OTHER);
        assert_eq!((&less.id, less.to), (&end.id, on), "{name}");
        for exit in was.iter().filter(|exit| exit.id != end.id) {
            assert!(boxes(&page).contains(exit), "{name}: {exit:?}");
        }
        let leave = found(&page, on, "press", KEY);
        let up = found(&page, leave.to, "release", KEY);
        // The recording runs on to where the next one starts, or to rest.
        let starts_again = json!([{ "kind": "step", "action": "start_recording",
            "need": "no_recording", "exit": start.id, "recorded": "shown" }]);
        let goes_on = json!([{ "kind": "end-of-recording", "state": leave.to, "keys": [] }]);
        let wanted = [
            ((&start, StatePhase::Idle), &starts_again),
            ((&start, StatePhase::Text), &starts_again),
            ((&end, StatePhase::Text), &starts_again),
            ((&leave, StatePhase::Text), &goes_on),
            ((&up, StatePhase::Text), &goes_on),
        ];
        let wanted = wanted.map(|((exit, phase), lacks)| {
            let place = (exit.id.clone(), exit.from, phase);
            (place, lacks.clone())
        });
        assert_eq!(places_not_running(&page, platform), wanted, "{name}");

        // On the way without a recording all goes on to rest as it was drawn,
        // and the key that would start one is the app's in front.
        let press = found(&page, 0, "press", KEY);
        let release = found(&page, held, "release", KEY);
        let way = [press.id, release.id, leave.id, up.id].to_vec();
        for keys in [&[KEY, KEY][..], &[KEY, OTHER, KEY]] {
            let (taken, state) = taps(&page, platform, keys);
            assert_eq!((&taken, state), (&way, 0), "{name}: {keys:?}");
        }
    });
}

/// The only way out leads back into the state itself: there is an exit, so it
/// looks like an end, and it is none.
#[test]
fn a_state_that_only_leads_to_itself_doesnt_run() {
    each(|mut page, platform, name| {
        page.made(adds(circle(0), "press", KEY, new(0), &[]));
        let press = found(&page, 0, "press", KEY);
        page.made(adds(
            circle(press.to),
            "release",
            KEY,
            circle(press.to),
            &[],
        ));
        let back = found(&page, press.to, "release", KEY);
        let mut both = vec![press.id.clone(), back.id];
        both.sort();
        assert_eq!(boxes_not_running(&page, platform), both, "{name}");
        let told = not_running(&page, platform);
        let of_press = told.into_iter().find(|(id, _)| *id == press.id).unwrap().1;
        let lacks = json!([{ "kind": "way-to-rest", "state": press.to }]);
        assert_eq!(of_press, lacks, "{name}");
    });
}

/// Two ways into one state, one with a recording and one without: the way
/// without is told which action has none there, and so is the end where the
/// picture shows its state without one. On the other way both run.
#[test]
fn a_way_without_a_recording_is_told_which_action_needs_one() {
    each(|mut page, platform, name| {
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "press", KEY, new(1), &ENDS),
            adds(new(1), "release", KEY, circle(0), &[]),
        ]}));
        let with = found(&page, 0, "press", KEY);
        page.made(adds(circle(0), "press", OTHER, circle(with.to), &[]));
        let without = found(&page, 0, "press", OTHER);
        assert_eq!(without.to, with.to, "{name}");
        let end = found(&page, with.to, "press", KEY);
        let lacks = json!([{ "kind": "step", "action": "stop_recording",
            "need": "shown_recording", "exit": end.id, "recorded": "on_other_ways" }]);
        let wanted = [
            ((end.id.clone(), end.from, StatePhase::Idle), lacks.clone()),
            ((without.id, 0, StatePhase::Idle), lacks),
        ];
        assert_eq!(places_not_running(&page, platform), wanted, "{name}");

        let up = found(&page, end.to, "release", KEY);
        let way = [with.id, end.id, up.id].to_vec();
        for keys in [&[KEY, KEY][..], &[OTHER, KEY, KEY]] {
            let (taken, state) = taps(&page, platform, keys);
            assert_eq!((&taken, state), (&way, 0), "{name}: {keys:?}");
        }
        let (taken, state) = taps(&page, platform, &[OTHER]);
        assert_eq!((taken, state), (Vec::new(), 0), "{name}");
    });
}

/// "×" on an action another one of the box needs: the box is kept as it is
/// drawn then, and it alone stops, also in the file read anew. The dictation it
/// ended has another end, so that one goes on.
#[test]
fn a_box_without_an_action_another_one_needs_is_kept_and_stops_alone() {
    each(|mut page, platform, name| {
        page.made(json!({ "op": "several", "edits": [
            adds(circle(0), "press", KEY, new(0), &STARTS),
            adds(new(0), "release", KEY, new(1), &[]),
            adds(new(1), "press", KEY, new(2), &ENDS),
            adds(new(2), "release", KEY, circle(0), &[]),
            adds(new(1), "press", OTHER, new(3), &ENDS),
            adds(new(3), "release", OTHER, circle(0), &[]),
            adds(circle(0), "press", OTHER, new(4), &STARTS),
            adds(new(4), "release", OTHER, circle(0), &ENDS),
        ]}));
        assert_eq!(not_running(&page, platform), [], "{name}: drawn whole");
        let held = found(&page, 0, "press", KEY).to;
        let on = found(&page, held, "release", KEY).to;
        let end = found(&page, on, "press", OTHER);
        let after = found(&page, end.to, "release", OTHER);
        let others = |page: &Page| -> Vec<EditableExit> {
            let boxes = boxes(page).into_iter();
            boxes.filter(|exit| exit.id != end.id).collect()
        };
        let (was, others_were) = (boxes(&page), others(&page));
        let does =
            |steps: &Value| json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });

        let less = steps(&["stop_recording", "history", "insert"]);
        page.made(does(&less));
        for time in ["changed", "started anew"] {
            let of_it = found(&page, on, "press", OTHER);
            assert_eq!((&of_it.id, of_it.to), (&end.id, end.to), "{name}, {time}");
            assert_eq!(of_it.steps, less, "{name}, {time}: as it was drawn");
            assert_eq!(others(&page), others_were, "{name}, {time}");
            let mut told = not_running(&page, platform);
            // What only it leads to is come to by no way.
            told.retain(|(id, _)| *id != after.id);
            let lacks = json!([{ "kind": "step", "action": "history",
                "need": "recognize", "exit": end.id, "recorded": "shown" }]);
            assert_eq!(told, [(end.id.clone(), lacks)], "{name}, {time}");
            starts_again(&mut page, platform, name);
        }

        page.made(does(&steps(&ENDS)));
        assert_eq!(boxes(&page), was, "{name}: put in again");
        assert_eq!(not_running(&page, platform), [], "{name}: it runs again");
    });
}

/// The starts of a state deleted, only a spoken instruction leads there any
/// more, and its ends are none of an instruction's. That is said at the boxes;
/// each deletion is stored, and the key lists never step in.
#[test]
fn a_start_deleted_is_stored_whatever_is_recorded_behind_it_then() {
    each(|mut page, platform, name| {
        let ends_a_text =
            |exit: &&EditableExit| exit.on == "press" && exit.phase == "text" && exit.end.is_some();
        let state = boxes(&page).iter().find(ends_a_text).unwrap().from;
        page.made(adds(
            circle(0),
            "press",
            OTHER,
            circle(state),
            &["start_instruction"],
        ));
        let starts = |page: &Page| -> Option<EditableExit> {
            let mut all = boxes(page).into_iter();
            all.find(|exit| {
                let steps = exit.steps.to_string();
                exit.from == 0
                    && exit.keys.as_deref() != Some(OTHER)
                    && (steps.contains("start_recording") || steps.contains("start_secret"))
            })
        };
        while let Some(start) = starts(&page) {
            let mut left = boxes(&page);
            left.retain(|exit| exit.id != start.id);
            let done = page.remove(&start.id);
            let done = done.unwrap_or_else(|code| panic!("{name}, {start:?}: {code}"));
            assert_eq!(done.told, Told::Changed, "{name}");
            let is = boxes(&page).into_iter().map(|exit| exit.id);
            assert!(
                is.eq(left.into_iter().map(|exit| exit.id)),
                "{name}: that box alone"
            );
            starts_again(&mut page, platform, name);
        }
    });
}

/// A command from outside ends a dictation as every box of that command does:
/// one that says something else can't be carried out. It is stored as it is
/// drawn and doesn't run, and every other box does.
#[test]
fn what_one_box_of_a_command_does_may_differ_and_then_it_alone_doesnt_run() {
    each(|mut page, platform, name| {
        let of_command = |exit: &&EditableExit| {
            exit.on == "command" && exit.phase == "text" && exit.end.is_some()
        };
        let end = boxes(&page).iter().find(of_command).unwrap().clone();
        let before = boxes_not_running(&page, platform);
        let onto = steps(&["stop_recording", "recognize", "history", "clipboard"]);
        let done = page.make(&json!({ "op": "set_steps_of_end", "exit": end.id, "steps": onto }));
        assert_eq!(done.map(|done| done.told), Ok(Told::Changed), "{name}");
        for time in ["changed", "started anew"] {
            let now = boxes(&page).into_iter().find(|exit| exit.id == end.id);
            assert_eq!(now.unwrap().steps, onto, "{name}, {time}");
            let mut told = not_running(&page, platform);
            told.retain(|(id, _)| !before.contains(id));
            let lacks = json!([{ "kind": "not-carried-out", "exit": end.id }]);
            assert_eq!(told, [(end.id.clone(), lacks)], "{name}, {time}");
            starts_again(&mut page, platform, name);
        }
    });
}
