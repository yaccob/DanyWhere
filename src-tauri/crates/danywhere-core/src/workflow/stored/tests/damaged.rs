//! A settings file in which the workflow a person drew, or its note of the
//! lists it was drawn beside, is damaged: the drawn one stays the layer's, and
//! the lists make one only where a note that reads names others.

use super::own_keys::{Rig, WORK};
use super::*;
use crate::workflow::edit::Edit;

const START: &str = "ctrl+f9";
const END: &str = "ctrl+f11";
const LAYERS: [&str; 2] = [DEFAULT_PROFILE_ID, WORK];

type Damage = (&'static str, fn(&mut Value));

/// What a file may have in place of the note.
const OF_THE_NOTE: [Damage; 7] = [
    ("no note", |stored| {
        stored.as_object_mut().unwrap().remove(FROM_LISTS);
    }),
    ("a note that is no object", |stored| {
        stored[FROM_LISTS] = json!("none");
    }),
    ("a note without its checksum", |stored| {
        let note = stored[FROM_LISTS].as_object_mut().unwrap();
        note.remove("sha256");
    }),
    ("a checksum of another type", |stored| {
        stored[FROM_LISTS]["sha256"] = json!(7);
    }),
    ("a lossless of another type", |stored| {
        stored[FROM_LISTS]["lossless"] = json!("no");
    }),
    ("lists of another type", |stored| {
        stored[FROM_LISTS]["lists"] = json!([]);
    }),
    ("a switch of another type", |stored| {
        stored[FROM_LISTS]["names_check"] = json!("off");
    }),
];

/// What a file may have in place of the workflow, its note included or not.
const OF_THE_WORKFLOW: [Damage; 4] = [
    ("a workflow that is a number", |stored| *stored = json!(42)),
    ("a workflow that is a text", |stored| *stored = json!("x")),
    ("exits of another type", |stored| {
        stored["exits"] = json!("none")
    }),
    ("no format", |stored| {
        stored.as_object_mut().unwrap().remove("format");
    }),
];

/// Factory lists, the names checked by a language model, and in layer `id` a
/// start of its own on [`START`] with an end on [`END`], which checks none.
fn drawn(platform: KeyPlatform, id: &str) -> Rig {
    let mut rig = Rig::on(platform);
    rig.store(|settings| {
        let switch = [("word_list_llm_check", json!(true))];
        crate::profile_layers::set_default_values(settings, &switch)
    })
    .unwrap();
    let adds = |from: Value, keys: &str, to: Value, steps: &[&str]| {
        let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
        json!({ "op": "add_exit", "from": from, "on": "press", "keys": keys, "to": to,
                "steps": steps, "like": null })
    };
    let (rest, records) = (json!({ "circle": 0 }), json!({ "new": 1 }));
    let ending = ["stop_recording", "recognize", "history", "insert"];
    let edits = [
        adds(rest.clone(), START, records.clone(), &["start_recording"]),
        adds(records, END, rest, &ending),
    ];
    let edit: Edit = serde_json::from_value(json!({ "op": "several", "edits": edits })).unwrap();
    rig.edit(id, &edit).unwrap();
    rig.restart();
    assert!(starts(&rig, id), "{platform:?}, {id}: drawn");
    rig
}

/// Whether a key registered at rest in layer `id` is [`START`], and the
/// workflow that runs there the stored one.
fn starts(rig: &Rig, id: &str) -> bool {
    let (settings, values) = (&rig.settings, rig.values(id));
    let library = settings.keyboard_implementation;
    let (made, source) = runs(&values, settings.hold_threshold_ms, rig.platform, library);
    let at_rest = crate::workflow::registration::at_rest_of(Vec::new(), &values, &made);
    let is_start = |keys: &str| crate::key_sides::identical_press(keys, START);
    source == Source::Stored && at_rest.iter().any(|key| is_start(&key.current_binding))
}

/// The workflow layer `id` holds in `stored`, the settings as JSON.
fn in_file<'a>(stored: &'a mut Value, id: &str) -> &'a mut Value {
    if id == DEFAULT_PROFILE_ID {
        return &mut stored["default_values"][FIELD];
    }
    let mut profiles = stored["profiles"].as_array_mut().unwrap().iter_mut();
    let profile = profiles.find(|profile| profile["id"] == id).unwrap();
    &mut profile["values"][FIELD]
}

/// `rig` at the next start, with the workflow of layer `id` in its file changed
/// by `damage`; what stood there then.
fn started_with(rig: &Rig, id: &str, damage: impl Fn(&mut Value)) -> (Rig, Value) {
    let platform = rig.platform;
    let mut stored = serde_json::to_value(&rig.settings).unwrap();
    damage(in_file(&mut stored, id));
    let damaged = in_file(&mut stored, id).clone();
    let mut settings = crate::settings::loaded_before_workflows_for(&facts(platform), stored);
    let kept = settle(&mut settings, platform, Some(&rig.kept)).kept;
    let started = Rig {
        settings,
        kept,
        platform,
    };
    (started, damaged)
}

/// What layer `id` lost from `was` to `now`; none where the drawn workflow is
/// there with its note, its start is registered and the next start changes
/// nothing.
fn lost(was: &Rig, now: &Rig, id: &str) -> Vec<&'static str> {
    let mut lost = Vec::new();
    if was.values(id).workflow != now.values(id).workflow {
        lost.push("another workflow");
    }
    if !starts(now, id) {
        lost.push("its start isn't registered");
    }
    let mut again = now.settings.clone();
    let settled = settle(&mut again, now.platform, Some(&now.kept));
    if settled.changed || settled.kept != now.kept {
        lost.push("the next start changes it");
    }
    lost
}

/// Every case of `damages` in the defaults and in a profile on each system that
/// loses something, with `kept` beside the settings or nothing.
fn losses(damages: &[Damage], kept: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for id in LAYERS {
            let mut rig = drawn(platform, id);
            if !kept {
                rig.kept = Kept::default();
            }
            for (name, damage) in damages {
                let (now, _) = started_with(&rig, id, damage);
                let lost = lost(&rig, &now, id);
                if !lost.is_empty() {
                    wrong.push(format!("{name}, {platform:?}, {id}: {lost:?}"));
                }
            }
        }
    }
    wrong
}

#[test]
fn a_drawn_workflow_stays_whatever_is_wrong_with_its_note() {
    for kept in [true, false] {
        let wrong = losses(&OF_THE_NOTE, kept);
        assert!(wrong.is_empty(), "kept {kept}, {}: {wrong:#?}", wrong.len());
    }
}

#[test]
fn a_drawn_workflow_that_doesnt_read_is_the_one_kept_beside_the_settings() {
    let wrong = losses(&OF_THE_WORKFLOW, true);
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

#[test]
fn what_didnt_read_is_kept_and_hides_nothing_that_can_be_brought_back() {
    for id in LAYERS {
        let rig = drawn(KeyPlatform::Macos, id);
        for (name, damage) in OF_THE_WORKFLOW {
            let (now, damaged) = started_with(&rig, id, damage);
            let earlier = now.kept.layers[id].earlier.as_ref();
            let earlier = earlier.map(|earlier| &earlier.workflow);
            assert!(earlier == Some(&damaged), "{name}, {id}");
            // The page goes on offering what it did.
            let offered = |rig: &Rig| {
                let state = previous(&rig.settings, Some(&rig.kept), id, rig.platform);
                state.expect("something to bring back").id
            };
            assert_eq!(offered(&now), offered(&rig), "{name}, {id}");
        }
    }
}

/// The lists changed outside the app and the drawn workflow doesn't read: it
/// is in no other place than beside the settings, and stays there.
#[test]
fn a_drawn_workflow_that_doesnt_read_beside_other_lists_can_be_brought_back() {
    let platform = KeyPlatform::Macos;
    let id = DEFAULT_PROFILE_ID;
    let rig = drawn(platform, id);
    let mut stored = serde_json::to_value(&rig.settings).unwrap();
    *in_file(&mut stored, id) = json!(42);
    for lists in ["", "/default_values"] {
        let end = stored.pointer_mut(&format!("{lists}/end_keys/0")).unwrap();
        end["append_text"] = json!("{Tab}");
    }
    let mut settings = crate::settings::loaded_before_workflows_for(&facts(platform), stored);
    let kept = settle(&mut settings, platform, Some(&rig.kept)).kept;
    let mut now = Rig {
        settings,
        kept,
        platform,
    };
    assert!(!starts(&now, id), "the lists make one");
    let layer = &now.kept.layers[id];
    let mut replaced = layer.earlier.iter().chain(&layer.older);
    assert!(replaced.any(|earlier| earlier.workflow == json!(42)));
    bring_back(&mut now.settings, &now.kept, id, platform).unwrap();
    assert!(starts(&now, id), "the drawn one is back");
}

#[test]
fn a_note_that_reads_and_names_other_lists_lets_the_lists_make_one_and_the_drawn_can_be_brought_back(
) {
    for platform in SYSTEMS {
        for id in LAYERS {
            let case = format!("{platform:?}, {id}");
            let rig = drawn(platform, id);
            let (mut now, damaged) = started_with(&rig, id, |stored| {
                for name in ["sha256", "lists"] {
                    stored[FROM_LISTS][name] = json!("0".repeat(64));
                }
            });
            assert!(!starts(&now, id), "{case}");
            let earlier = now.kept.layers[id].earlier.as_ref();
            assert!(earlier.unwrap().workflow == damaged, "{case}");
            bring_back(&mut now.settings, &now.kept, id, platform).unwrap();
            assert!(starts(&now, id), "{case}: back");
        }
    }
}

/// One nobody drew is no drawn one for lack of its note.
#[test]
fn a_workflow_the_lists_make_stays_theirs_whatever_is_wrong_with_its_note() {
    for platform in SYSTEMS {
        let rig = Rig::on(platform);
        for (name, damage) in OF_THE_NOTE {
            let (now, _) = started_with(&rig, DEFAULT_PROFILE_ID, damage);
            let is = |rig: &Rig| rig.values(DEFAULT_PROFILE_ID).workflow;
            assert!(is(&now) == is(&rig), "{name}, {platform:?}");
            assert!(replaced_in(&now.kept).is_empty(), "{name}, {platform:?}");
        }
    }
}

/// One of a newer form stays as that build wrote it, note and all, and what
/// runs is the lists'.
#[test]
fn a_workflow_of_a_newer_form_stays_as_it_is_whatever_is_wrong_with_its_note() {
    for id in LAYERS {
        let rig = drawn(KeyPlatform::Macos, id);
        for (name, damage) in OF_THE_NOTE {
            let (now, damaged) = started_with(&rig, id, |stored| {
                stored["format"] = json!(2);
                damage(stored);
            });
            assert!(now.values(id).workflow == Some(damaged), "{name}, {id}");
            assert!(!starts(&now, id), "{name}, {id}");
        }
    }
}

/// The smallest case through the file itself: read twice, written once.
#[test]
fn a_start_drawn_on_a_new_key_is_registered_after_the_note_went_missing_in_the_file() {
    let platform = crate::settings::system_platform();
    let id = DEFAULT_PROFILE_ID;
    let rig = drawn(platform, id);
    let mut stored = serde_json::to_value(&rig.settings).unwrap();
    let gone = in_file(&mut stored, id).as_object_mut().unwrap();
    assert!(gone.remove(FROM_LISTS).is_some());
    let memory = MemoryFile::holding(stored).with_kept(rig.kept.to_json());
    let loaded = |memory: &MemoryFile| Rig {
        settings: crate::settings::load(memory),
        kept: Kept::read(&memory.kept().unwrap()).unwrap(),
        platform,
    };
    let now = loaded(&memory);
    assert!(starts(&now, id));
    let in_the_file = in_file(&mut memory.stored().unwrap(), id).clone();
    assert!(from_lists_of(&in_the_file).is_some(), "noted anew");
    let writes = memory.writes();
    assert!(starts(&loaded(&memory), id));
    assert_eq!(memory.writes(), writes);
}
