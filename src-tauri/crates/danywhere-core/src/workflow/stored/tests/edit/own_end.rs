//! An end of a box's own (`edit::own_end`): a recording added with how it
//! ends, like no end there is. As the page hands it over, through what is
//! stored, undo, and an export and its import.

use std::collections::HashSet;

use super::*;
use crate::end_keys::EndChoice;
use crate::workflow::edit::of_end::end_groups;
use crate::workflow::edit::{LIKE, STANDS_FOR};
use crate::workflow::{page, Exit};

/// How the recording of the new branch ends: at a press, a release or a hold
/// time of the key that starts it.
const ENDS_ON: [&str; 3] = ["press", "release", "time"];

fn steps(actions: &[&str]) -> Value {
    actions.iter().map(|step| json!({ "do": step })).collect()
}

const TEXT: [&str; 4] = ["stop_recording", "recognize", "history", "insert"];
const TEXT_REWORKED: [&str; 5] = [
    "stop_recording",
    "recognize",
    "post_process",
    "history",
    "insert",
];
const INSTRUCTION: [&str; 5] = [
    "stop_recording",
    "recognize",
    "post_process_with_instruction",
    "history",
    "insert",
];

/// The user's branch: ⌥F9 down and up leads into a state where Space starts
/// `starts`, and ends it `on` the same key as `ending` says.
fn branch(on: &str, starts: &str, ending: &[&str]) -> Value {
    let new = |nr: u32| json!({ "new": nr });
    let rest = json!({ "circle": 0 });
    let adds = |from: &Value, on: &str, keys: &str, to: &Value, steps: Value| {
        json!({ "op": "add_exit", "from": from, "on": on, "keys": keys, "to": to,
                "steps": steps, "like": null })
    };
    let none = || json!([]);
    let mut edits = vec![
        adds(&rest, "press", "option+f9", &new(1), none()),
        adds(&new(1), "release", "option+f9", &new(2), none()),
        adds(&new(2), "press", "space", &new(3), steps(&[starts])),
    ];
    match on {
        "press" => edits.extend([
            adds(&new(3), "release", "space", &new(4), none()),
            adds(&new(4), "press", "space", &new(5), steps(ending)),
            adds(&new(5), "release", "space", &rest, none()),
        ]),
        "release" => edits.push(adds(&new(3), "release", "space", &rest, steps(ending))),
        _ => edits.extend([
            adds(&new(3), "time", "space", &new(5), steps(ending)),
            adds(
                &new(3),
                "release",
                "space",
                &rest,
                steps(&["discard_recording"]),
            ),
            adds(&new(5), "release", "space", &rest, none()),
        ]),
    }
    json!({ "op": "several", "edits": edits })
}

/// The settings with a profile, whose dictations post-process on request.
fn fresh() -> MemoryFile {
    let mut settings = three_profiles_before();
    let on_request = crate::settings::PostProcessMode::WithInstructionKey;
    settings.post_process_mode = on_request;
    if let Some(defaults) = &mut settings.default_values {
        defaults.post_process_mode = on_request;
    }
    MemoryFile::holding(serde_json::to_value(settings).unwrap())
}

fn make(memory: &MemoryFile, change: &Value) -> Result<page::WorkflowEdited, String> {
    let mut out = None;
    crate::settings::update(memory, |settings| {
        out = Some(page::edit(settings, &Scope::Defaults, change, platform())?);
        Ok(())
    })?;
    Ok(out.unwrap())
}

/// The exit that ends the branch's recording in layer `id`, which runs, and
/// the end it stands for.
fn own_end(settings: &AppSettings, id: &str) -> (Made, Exit, EndChoice) {
    let (made, source) = what_runs(settings, id);
    assert_eq!(source, Source::Stored);
    let ends = made
        .workflow
        .exits
        .iter()
        .find_map(|exit| match made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) if exit.keys.as_deref() == Some("space") => {
                Some((exit.clone(), end.clone()))
            }
            _ => None,
        });
    let (exit, end) = ends.expect("Space ends it");
    (made, exit, end)
}

fn actions(steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .map(|step| step.action.name().to_string())
        .collect()
}

#[test]
fn a_recording_is_added_with_an_end_like_no_other_and_stays_through_everything() {
    // Nothing asks for how it ends and what happens to its text together, so
    // each of either comes once.
    for (on, starts, ending) in [
        ("press", "start_recording", &TEXT[..]),
        ("release", "start_instruction", &INSTRUCTION[..]),
        ("time", "start_recording", &TEXT_REWORKED[..]),
    ] {
        let what = format!("{on}, {ending:?}");
        let memory = fresh();
        let before = crate::settings::load(&memory);
        // No end is left it could be like.
        let exits = what_runs(&before, DEFAULT_PROFILE_ID).0.workflow.exits;
        let gone = |exit: &Exit| json!({ "op": "remove_exit", "exit": exit.id });
        let gone: Vec<Value> = exits.iter().map(gone).collect();
        make(&memory, &json!({ "op": "several", "edits": gone })).unwrap();
        let empty = crate::settings::load(&memory);
        let done = make(&memory, &branch(on, starts, ending))
            .unwrap_or_else(|code| panic!("{what}: {code}"));
        let settings = crate::settings::load(&memory);
        let (made, exit, end) = own_end(&settings, DEFAULT_PROFILE_ID);
        assert_eq!(end, EndChoice::OfBox(exit.id.clone()), "{what}");
        assert_eq!(actions(&exit.steps), ending, "{what}");
        // The dictation's end carries out what the box says, and History
        // names the box.
        let spoken = starts == "start_instruction";
        let snapshot = ended(&settings, Some(FOLLOWS), &end);
        let carried = match spoken {
            true => &snapshot.carried_after_instruction,
            false => &snapshot.carried,
        };
        let carried = carried.as_ref().expect("its steps");
        assert_eq!(actions(carried), ending, "{what}");
        let id = format!("box:{}", exit.id);
        assert_eq!(snapshot.end.id, id);
        assert_eq!(crate::end_keys::choice_of_id(&snapshot.values, &id), end);
        let held = layer(&settings, DEFAULT_PROFILE_ID);
        assert!(crate::end_keys::find_end(&held, &id).is_some());
        assert!(crate::end_keys::find_end(&held, "box:nowhere").is_none());

        // An export and its import.
        let imported = imported_through_update(&memory, |values, settings| {
            *values = layer(settings, DEFAULT_PROFILE_ID);
        });
        let with_it = crate::settings::load(&memory);
        let (there, _, its) = own_end(&with_it, &imported);
        assert_eq!(bare(&there.workflow), bare(&made.workflow), "{what}");
        assert_eq!(its, end);

        // Undone, and done once more.
        make(&memory, &done.undo.unwrap()).unwrap();
        let undone = crate::settings::load(&memory);
        assert_eq!(
            workflow_of(&layer(&undone, DEFAULT_PROFILE_ID)),
            workflow_of(&layer(&empty, DEFAULT_PROFILE_ID)),
            "{what}"
        );
        make(&memory, &branch(on, starts, ending)).unwrap();
        own_end(&crate::settings::load(&memory), DEFAULT_PROFILE_ID);
    }
}

/// The id and the key History keeps of the end `snapshot` took.
fn kept_in_history(snapshot: &crate::dictation_snapshot::DictationSnapshot) -> (String, String) {
    let end = snapshot.recorded_end();
    assert_eq!(end.name, "");
    (end.id, end.shortcut)
}

/// History names the key of the box a dictation ended at, as it names that
/// of an end of the lists; in a profile that follows the defaults' workflow
/// too, whose values hold no copy of it.
#[test]
fn history_keeps_the_key_of_the_box_a_dictation_ended_at() {
    for on in ENDS_ON {
        let memory = fresh();
        make(&memory, &branch(on, "start_recording", &TEXT)).unwrap();
        let settings = crate::settings::load(&memory);
        let (_, exit, end) = own_end(&settings, DEFAULT_PROFILE_ID);
        let kept = (format!("box:{}", exit.id), "space".to_string());
        // Of another application's profile, and the same as the one in use.
        let follows = crate::profiles::values_of(&settings, FOLLOWS).unwrap();
        let mut in_use = crate::app_profiles::with_values(&settings, Some(&follows));
        in_use.active_profile_id = FOLLOWS.to_string();
        for (settings, layer) in [(&settings, Some(FOLLOWS)), (&in_use, None)] {
            let what = format!("{on}, {layer:?}");
            let snapshot = ended(settings, layer, &end);
            assert_eq!(kept_in_history(&snapshot), kept, "{what}");
            let after = end.clone().with_instruction_key();
            let snapshot = ended(settings, layer, &after);
            assert_eq!(kept_in_history(&snapshot), kept, "{what}");
        }
    }
}

/// An end the lists have, with another key added in the diagram: History keeps the
/// one that was pressed, and the end is found again by its id, whatever that was.
#[test]
fn history_keeps_the_key_that_was_pressed_of_an_end_of_the_lists() {
    let memory = fresh();
    let settings = crate::settings::load(&memory);
    let held = layer(&settings, DEFAULT_PROFILE_ID);
    let entry = held.end_keys[0].clone();
    let own = entry.shortcut.clone();
    let mut exits = workflow_of(&held).exits.into_iter();
    let exit = exits.find(|exit| {
        let first = exit.steps.first().map(|step| &step.action);
        exit.keys.as_ref() == Some(&own) && first == Some(&Action::StopRecording)
    });
    let exit = exit.expect("the end");
    let several = json!({ "op": "set_keys", "exit": exit.id, "keys": [own, "f5"] });
    make(&memory, &several).unwrap();
    let settings = crate::settings::load(&memory);
    let end = EndChoice::Key(entry.id.clone());
    let follows = crate::profiles::values_of(&settings, FOLLOWS).unwrap();
    let values = crate::workflow::stored::followed(&settings, follows);
    let found = |keys: &str| crate::end_keys::find_end_taken(&values, &entry.id, keys, None);
    let kept = |pressed: &str| {
        let snapshot = ended(&settings, Some(FOLLOWS), &end);
        snapshot
            .ended_by(pressed, Default::default())
            .recorded_end()
    };
    for pressed in [&*own, "f5"] {
        let kept = kept(pressed);
        assert_eq!((&*kept.id, &*kept.shortcut), (&*entry.id, pressed));
        assert_eq!(found(pressed), Some(entry.clone()));
    }
    // One that isn't the end's says nothing, as where a command ended it.
    assert_eq!(kept("g").shortcut, own);
    assert_eq!(kept("toggle").shortcut, own);
    assert_eq!(found("g"), Some(entry.clone()));
}

/// Of an end on several keys it is the one that was pressed, and the end is found
/// again by it.
#[test]
fn history_keeps_the_key_that_was_pressed_of_several() {
    let keys = ["space", "return", "shift+return"];
    let memory = fresh();
    make(&memory, &branch("press", "start_recording", &TEXT)).unwrap();
    let (_, exit, _) = own_end(&crate::settings::load(&memory), DEFAULT_PROFILE_ID);
    let several = json!({ "op": "set_keys", "exit": exit.id, "keys": keys });
    make(&memory, &several).unwrap();
    let settings = crate::settings::load(&memory);
    let (_, exit, end) = own_end(&settings, DEFAULT_PROFILE_ID);
    let id = format!("box:{}", exit.id);
    for pressed in keys {
        let snapshot = ended(&settings, Some(FOLLOWS), &end);
        let snapshot = snapshot.ended_by(pressed, Default::default());
        let kept = (id.clone(), pressed.to_string());
        assert_eq!(kept_in_history(&snapshot), kept);
        let values = layer(&settings, DEFAULT_PROFILE_ID);
        let again = crate::end_keys::find_end(&values, &kept.0);
        assert_eq!(again.expect("the end").id, id, "{pressed}");
        let choice = crate::end_keys::choice_of_id(&values, &kept.0);
        assert_eq!(choice, end, "{pressed}");
    }

    // One for any other key says none: which was typed stays out of History.
    let any = json!({ "op": "set_event", "exit": exit.id, "on": "press", "keys": "other" });
    make(&memory, &any).unwrap();
    let settings = crate::settings::load(&memory);
    let snapshot = ended(&settings, Some(FOLLOWS), &end).ended_by("g", Default::default());
    assert_eq!(kept_in_history(&snapshot), (id, String::new()));
}

/// The key is the one that ended it, of the workflow its recording followed,
/// not one the box got while it ran.
#[test]
fn history_keeps_the_key_the_box_had_while_the_dictation_was_recorded() {
    let memory = fresh();
    make(&memory, &branch("press", "start_recording", &TEXT)).unwrap();
    let settings = crate::settings::load(&memory);
    let (_, exit, end) = own_end(&settings, DEFAULT_PROFILE_ID);
    let began = crate::workflow::make(
        &layer(&settings, FOLLOWS),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let followed = crate::workflow::Followed {
        layer: FOLLOWS.to_string(),
        kept: std::sync::Arc::new(began),
    };
    let change = json!({ "op": "change_key", "exits": [exit.id], "keys": "f6" });
    make(&memory, &change).unwrap();
    let settings = crate::settings::load(&memory);
    let inputs = || crate::dictation_snapshot::SnapshotInputs {
        stored: &settings,
        own_profile: Some(crate::app_profiles::DictationProfile {
            id: FOLLOWS.to_string(),
            values: crate::profiles::values_of(&settings, FOLLOWS).unwrap(),
        }),
        end: &end,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    let key = |followed| {
        let snapshot = crate::dictation_snapshot::build_followed(inputs(), followed);
        kept_in_history(&snapshot).1
    };
    assert_eq!(key(Some(&followed)), "space");
    assert_eq!(key(None), "f6");
}

/// A box on any other key says no key, and neither does one that is gone.
#[test]
fn no_key_is_made_up_for_a_box_on_any_other_key() {
    let memory = fresh();
    make(&memory, &branch("press", "start_recording", &TEXT)).unwrap();
    let settings = crate::settings::load(&memory);
    let (_, exit, end) = own_end(&settings, DEFAULT_PROFILE_ID);
    let mut values = layer(&settings, DEFAULT_PROFILE_ID);
    let key_on = |values: &ProfileValues, end: &EndChoice| {
        crate::end_keys::resolve(values, end, "start_key:start").shortcut
    };
    assert_eq!(key_on(&values, &end), "space");
    let gone = EndChoice::OfBox("nowhere".to_string());
    assert_eq!(key_on(&values, &gone), "");
    let exits = values.workflow.as_mut().unwrap()["exits"].as_array_mut();
    for one in exits.unwrap() {
        if one["id"] == json!(exit.id) {
            one["keys"] = json!(crate::workflow::model::OTHER_KEY);
        }
    }
    assert!(crate::workflow::edit::own_end::is_in(&values, &exit.id));
    assert_eq!(key_on(&values, &end), "");
}

/// It is coupled with no other end: beside the factory's, its steps change
/// alone, and theirs without it.
#[test]
fn its_steps_change_for_it_alone() {
    let memory = fresh();
    make(&memory, &branch("press", "start_recording", &TEXT)).unwrap();
    make(&memory, &branch_again()).unwrap();
    let settings = crate::settings::load(&memory);
    let (made, exit, _) = own_end(&settings, DEFAULT_PROFILE_ID);
    let groups = end_groups(&made.workflow, &made);
    let same = |id: &str| groups.values().filter(|name| *name == &groups[id]).count();
    assert_eq!(same(&exit.id), 1);
    let change =
        json!({ "op": "set_steps_of_end", "exit": exit.id, "steps": steps(&TEXT_REWORKED) });
    make(&memory, &change).unwrap();
    let settings = crate::settings::load(&memory);
    let (now, ..) = own_end(&settings, DEFAULT_PROFILE_ID);
    let changed: Vec<&Exit> = now
        .workflow
        .exits
        .iter()
        .filter(|exit| !made.workflow.exits.contains(exit))
        .collect();
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].id, exit.id);
}

/// The same branch on another key.
fn branch_again() -> Value {
    let text = branch("press", "start_recording", &TEXT).to_string();
    let text = text
        .replace("option+f9", "option+f8")
        .replace("\"space\"", "\"k\"");
    serde_json::from_str(&text).unwrap()
}

/// What the dictation's end can't carry out is stored and doesn't run, as for
/// any other.
#[test]
fn an_end_of_its_own_that_can_t_be_carried_out_doesnt_run() {
    let cases: [&[&str]; 2] = [
        &[
            "stop_recording",
            "recognize",
            "history",
            "post_process",
            "insert",
        ],
        &["stop_recording", "recognize", "insert", "history"],
    ];
    for ending in cases {
        let memory = fresh();
        make(&memory, &branch("press", "start_recording", ending)).unwrap();
        let settings = crate::settings::load(&memory);
        let (made, exit, _) = own_end(&settings, DEFAULT_PROFILE_ID);
        assert_eq!(made.stopped(), HashSet::from([exit.id]), "{ending:?}");
    }
}

/// "Insert" in the overlay ends no box; what happens to its text is what the
/// box of the end shortcut says, also where the one box of it left has an end of
/// its own by a change. Only that end post-processes here: the box of another
/// would lose it.
#[test]
fn insert_does_as_the_box_that_got_an_end_of_its_own() {
    let mut settings = crate::settings::load(&fresh());
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.end_keys[0].post_processes = true;
    defaults.workflow = None;
    settings.end_keys = defaults.end_keys.clone();
    crate::profile_layers::propagate(&mut settings);
    let memory = MemoryFile::holding(serde_json::to_value(settings).unwrap());
    let insert = || {
        let settings = crate::settings::load(&memory);
        let snapshot = ended(&settings, Some(FOLLOWS), &EndChoice::InsertOnly);
        actions(snapshot.carried.as_ref().expect("its steps"))
    };
    make(&memory, &json!({ "op": "set_hold_ms", "ms": 700 })).unwrap();
    let before = insert();
    assert!(before.contains(&"post_process".to_string()), "{before:?}");
    let settings = crate::settings::load(&memory);
    let first = layer(&settings, DEFAULT_PROFILE_ID).end_keys[0].id.clone();
    let first = Origin::Ends(EndChoice::Key(first));
    let boxes = |settings: &AppSettings| -> Vec<Exit> {
        let (made, _) = what_runs(settings, DEFAULT_PROFILE_ID);
        let exits = made.workflow.exits.iter();
        exits
            .filter(|exit| exit.on != On::Command && made.origins.get(&exit.id) == Some(&first))
            .cloned()
            .collect()
    };
    // On Linux a recording ends only on a key that starts one.
    if platform() == crate::append_text::KeyPlatform::Linux {
        return;
    }
    let one = &boxes(&settings)[0];
    let beside = json!({
        "op": "add_exit", "from": { "circle": one.from }, "on": "press", "keys": "f8",
        "to": { "circle": one.to }, "steps": one.steps, "like": one.id,
    });
    make(&memory, &beside).unwrap();
    let changed = boxes(&crate::settings::load(&memory));
    {
        let exit = &changed[0];
        let mut steps = serde_json::to_value(&exit.steps).unwrap();
        let text = json!({ "do": "type_text", "text": "!" });
        steps.as_array_mut().unwrap().push(text);
        let change = json!({ "op": "set_steps_of_end", "exit": exit.id, "steps": steps });
        make(&memory, &change).unwrap();
    }
    for exit in &changed[1..] {
        make(&memory, &json!({ "op": "remove_exit", "exit": exit.id })).unwrap();
    }
    assert!(boxes(&crate::settings::load(&memory)).is_empty());
    assert_eq!(insert(), before);
}

/// A file in which one end of the lists inserts its text before the entry is
/// kept, which the app can't carry out: the keys it draws are registered as it
/// is loaded, not the lists'.
#[test]
fn a_file_with_a_box_that_isn_t_carried_out_keeps_the_keys_it_draws() {
    let memory = fresh();
    make(&memory, &branch("press", "start_recording", &TEXT)).unwrap();
    let mut settings = crate::settings::load(&memory);
    let registered = |settings: &AppSettings| -> Vec<String> {
        let values = layer(settings, DEFAULT_PROFILE_ID);
        let (hold_ms, library) = (settings.hold_threshold_ms, settings.keyboard_implementation);
        let kept = crate::workflow::kept::make(&values, hold_ms, platform(), library);
        let lists = crate::workflow::registration::list_bindings(&values, platform());
        let all = crate::workflow::registration::at_rest_of(lists, &values, &kept.made);
        all.into_iter().map(|one| one.current_binding).collect()
    };
    let drawn = registered(&settings);
    assert!(drawn.contains(&"option+f9".to_string()), "{drawn:?}");
    let stored = &mut settings.default_values.as_mut().unwrap().workflow;
    let mut workflow = Workflow::from_json(stored.as_ref().unwrap()).unwrap();
    let is_of_the_lists = |exit: &&mut Exit| {
        let inserts = exit.steps.iter().any(|step| step.action == Action::Insert);
        inserts && exit.on != On::Command && exit.id.starts_with('x')
    };
    let end = workflow.exits.iter_mut().find(is_of_the_lists).unwrap();
    let at = |action: Action| end.steps.iter().position(|step| step.action == action);
    let (kept, inserted) = (at(Action::History).unwrap(), at(Action::Insert).unwrap());
    end.steps.swap(kept, inserted);
    *stored = Some(workflow.to_json());
    assert_eq!(registered(&settings), drawn);
}

/// The defaults' box `id`: whether it runs, the entry it stands for, and whether
/// the file names one for it or a box it is like.
fn bound(memory: &MemoryFile, id: &str) -> (bool, Option<Origin>, bool) {
    let settings = crate::settings::load(memory);
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    let stands_for = made.origins.get(id).cloned();
    let (running, _) = crate::workflow::stored::what_runs(made);
    let runs = running.workflow.exits.iter().any(|exit| exit.id == id);
    let stored = settings.default_values.unwrap().workflow.unwrap();
    let mut exits = stored["exits"].as_array().unwrap().iter();
    let exit = exits.find(|exit| exit["id"] == json!(id)).unwrap();
    let named = exit.get(LIKE).is_some() || stored[STANDS_FOR].get(id).is_some();
    (runs, stands_for, named)
}

/// The first box of `memory`'s defaults that `is` one.
fn first(memory: &MemoryFile, is: impl Fn(&Exit) -> bool) -> Exit {
    let (made, _) = what_runs(&crate::settings::load(memory), DEFAULT_PROFILE_ID);
    let mut exits = made.workflow.exits.into_iter();
    exits.find(|exit| is(exit)).expect("there is one")
}

fn does(exit: &Exit, action: Action) -> bool {
    exit.steps.iter().any(|step| step.action == action)
}

/// What a key does that goes on from a recording to a spoken instruction.
fn spoken(exit: &Exit) -> bool {
    exit.on == On::Press
        && does(exit, Action::StopRecording)
        && does(exit, Action::StartInstruction)
}

/// The release that ends the recording of [`branch`].
fn lets_go(exit: &Exit) -> bool {
    exit.on == On::Release && exit.keys.as_deref() == Some("space")
}

fn does_now(id: &str, actions: &[&str]) -> Value {
    json!({ "op": "set_steps_of_end", "exit": id, "steps": steps(actions) })
}

/// What a box stands for is what it does now, however it came about: a release
/// begun as a spoken instruction and then given the actions of an end, at once or
/// emptied first, ends the recording like one added so; that end made an
/// instruction as the page does it, and back; and a start emptied only leads on,
/// and starts as before once it does so again.
#[test]
fn a_box_stands_for_what_it_does_now_however_it_came_about() {
    let an_end = |id: &str| {
        let end = EndChoice::OfBox(id.to_string());
        (true, Some(Origin::Ends(end)), false)
    };
    let mut wrong = Vec::new();
    let mut is = |what: &str, found: (bool, Option<Origin>, bool), wanted| {
        if found != wanted {
            wrong.push(format!("{what}: {found:?}, not {wanted:?}"));
        }
    };
    for emptied in [false, true] {
        let memory = fresh();
        make(&memory, &branch("release", "start_recording", &TEXT)).unwrap();
        is("added so", bound(&memory, "w4"), an_end("w4"));
        let of = first(&memory, spoken);
        for ending in [&TEXT[..], &TEXT_REWORKED] {
            let was = first(&memory, lets_go);
            let instructs = json!({ "op": "several", "edits": [
                { "op": "add_exit", "from": { "circle": was.from }, "on": "release", "keys": "space",
                  "to": { "new": 0 }, "steps": of.steps, "like": of.id },
                { "op": "remove_exit", "exit": was.id }] });
            make(&memory, &instructs).unwrap();
            let id = first(&memory, lets_go).id;
            let (_, stands_for, named) = bound(&memory, &id);
            assert!(named && matches!(stands_for, Some(Origin::Instructs { .. })));
            if emptied {
                make(&memory, &does_now(&id, &[])).unwrap();
                is("emptied", bound(&memory, &id), (false, None, false));
            }
            make(&memory, &does_now(&id, ending)).unwrap();
            let home = json!({ "op": "set_target", "exit": id, "to": { "circle": 0 } });
            make(&memory, &home).unwrap();
            is("then an end", bound(&memory, &id), an_end(&id));
        }
    }
    let memory = fresh();
    let starts = |exit: &Exit| {
        exit.from == REST && exit.on == On::Press && does(exit, Action::StartRecording)
    };
    let id = first(&memory, starts).id;
    let was = bound(&memory, &id);
    make(&memory, &does_now(&id, &[])).unwrap();
    let (_, stands_for, named) = bound(&memory, &id);
    is(
        "a start emptied",
        (true, stands_for, named),
        (true, None, false),
    );
    make(&memory, &does_now(&id, &["start_recording"])).unwrap();
    is("a start again", bound(&memory, &id), was);
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

/// A file an earlier build left such a box in, still named a spoken instruction's
/// and an end by its actions: read, it stays as it is written, and so it does
/// when something else changes; once its actions change it stands for what it does.
#[test]
fn a_box_still_named_for_what_it_was_runs_once_its_actions_change() {
    let memory = fresh();
    make(&memory, &branch("release", "start_recording", &TEXT)).unwrap();
    let (id, of) = (first(&memory, lets_go).id, first(&memory, spoken).id);
    let mut settings = crate::settings::load(&memory);
    let defaults = settings.default_values.as_mut().unwrap();
    let stored = defaults.workflow.as_mut().unwrap();
    stored[STANDS_FOR][&id] = stored[STANDS_FOR][&of].clone();
    let mut exits = stored["exits"].as_array_mut().unwrap().iter_mut();
    exits.find(|exit| exit["id"] == json!(id)).unwrap()[LIKE] = json!(of);
    let written = stored.clone();
    let memory = MemoryFile::holding(serde_json::to_value(settings).unwrap());
    let read = crate::settings::load(&memory)
        .default_values
        .unwrap()
        .workflow;
    assert_eq!(read, Some(written), "read, it is as it was written");
    let was = bound(&memory, &id);
    assert!(!was.0 && was.2, "{was:?}");
    make(&memory, &json!({ "op": "set_hold_ms", "ms": 700 })).unwrap();
    assert_eq!(bound(&memory, &id), was, "another change is not of it");
    make(&memory, &does_now(&id, &TEXT_REWORKED)).unwrap();
    let own = Origin::Ends(EndChoice::OfBox(id.clone()));
    assert_eq!(bound(&memory, &id), (true, Some(own), false));
}
