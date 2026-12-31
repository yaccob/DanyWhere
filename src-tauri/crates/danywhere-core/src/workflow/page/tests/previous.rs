//! The state a workflow had before its last change, brought back after a
//! restart: what is kept of each change and for which layer, what the page
//! says before, what comes back and what is refused.

use super::*;
use crate::settings::{KeyboardImplementation, PostProcessMode};
use crate::workflow::page::previous::{
    self, made_by, MissingKind, MissingPart, PreviousWorkflow, SpeechModelHere, WorkflowChanges,
};
use crate::workflow::planned::{replaced_by, PlannedChange};
use crate::workflow::stored::{MadeBy, STATES_KEPT};

const PROFILE: &str = "profile_1795300000001";

fn profile_scope() -> Scope {
    Scope::Profile {
        id: PROFILE.to_string(),
    }
}

/// A change of the page, or its undo, as `edit_workflow` stores it.
fn edited(memory: &MemoryFile, scope: &Scope, change: Value) -> WorkflowEdited {
    let mut out = None;
    crate::settings::update_made(memory, made_by(&change), |settings| {
        out = Some(edit(settings, scope, &change, platform())?);
        Ok(())
    })
    .unwrap_or_else(|code| panic!("{change}: {code}"));
    out.unwrap()
}

fn hold_ms(memory: &MemoryFile, scope: &Scope, ms: u32) -> WorkflowEdited {
    edited(memory, scope, json!({ "op": "set_hold_ms", "ms": ms }))
}

/// The same files as the next start of the app finds them.
fn restarted(memory: &MemoryFile) -> MemoryFile {
    let next = MemoryFile::holding(memory.stored().unwrap());
    let next = match memory.kept() {
        Some(kept) => next.with_kept(kept),
        None => next,
    };
    let _ = crate::settings::load(&next);
    next
}

fn every_model_here(_: &str) -> SpeechModelHere {
    SpeechModelHere {
        name: None,
        usable: true,
    }
}

/// What `get_previous_workflow` says.
fn offered(memory: &MemoryFile, scope: &Scope) -> Option<PreviousWorkflow> {
    let settings = crate::settings::load(memory);
    previous::previous(
        &settings,
        crate::settings::kept_workflows(memory).as_ref(),
        scope,
        platform(),
        &every_model_here,
    )
}

/// What `restore_previous_workflow` does with what is offered.
fn brought_back(memory: &MemoryFile, scope: &Scope) -> Result<Value, String> {
    let state = offered(memory, scope).expect("something to bring back").id;
    let mut undo = None;
    crate::settings::update_made(memory, MadeBy::Restored, |settings| {
        let kept = crate::settings::kept_workflows(memory);
        undo = Some(previous::restore(
            settings,
            kept.as_ref(),
            scope,
            &state,
            platform(),
        )?);
        Ok(())
    })?;
    Ok(undo.unwrap())
}

/// The starting picture, as `start_workflow_over` stores it.
fn started_over(memory: &MemoryFile, scope: &Scope) {
    crate::settings::update_made(memory, MadeBy::Anew, |settings| {
        start_over(settings, scope, &factory_values(), platform())
    })
    .unwrap();
}

/// Names `scope`'s first end shortcut, as the page does.
fn named(memory: &MemoryFile, scope: &Scope, name: &str) {
    crate::settings::update(memory, |settings| {
        let mut end = values_of(settings, scope).unwrap().end_keys[0].clone();
        end.name = name.to_string();
        crate::profile_layers::set_entry(
            settings,
            scope,
            "end_keys",
            &end.id.clone(),
            serde_json::to_value(end).unwrap(),
        )
    })
    .unwrap();
}

fn name_of(memory: &MemoryFile, scope: &Scope) -> String {
    let settings = crate::settings::load(memory);
    values_of(&settings, scope).unwrap().end_keys[0]
        .name
        .clone()
}

/// The page's undo of a template or a state brought back.
fn taken_back(memory: &MemoryFile, undo: &Value) {
    crate::settings::update_made(memory, MadeBy::TakenBack, |settings| {
        undo_template(settings, undo)
    })
    .unwrap();
}

/// The settings with a profile that follows the defaults.
fn with_profile() -> MemoryFile {
    let memory = fresh();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings
            .profiles
            .push(crate::profiles::Profile::new(PROFILE, "Follows", values));
        Ok(())
    })
    .unwrap();
    memory
}

/// An end shortcut on `keys` more in `scope`'s list, by the list itself.
fn end_in_the_list(memory: &MemoryFile, scope: &Scope, id: &str, keys: &str) {
    crate::settings::update(memory, |settings| {
        let mut ends = values_of(settings, scope).unwrap().end_keys;
        let mut end = ends[0].clone();
        end.id = id.to_string();
        end.name = String::new();
        end.shortcut = keys.to_string();
        ends.push(end);
        crate::profile_layers::set_value(
            settings,
            scope,
            "end_keys",
            serde_json::to_value(&ends).unwrap(),
        )
    })
    .unwrap();
}

/// `memory` once an older app, which knows the lists alone, gave the defaults
/// another end shortcut.
fn end_by_an_older_app(memory: &MemoryFile, id: &str, keys: &str) -> MemoryFile {
    let mut stored = memory.stored().unwrap();
    let mut end = stored["default_values"]["end_keys"][0].clone();
    end["id"] = json!(id);
    end["name"] = json!("");
    end["shortcut"] = json!(keys);
    let mut add = |place: &str| {
        let ends = stored.pointer_mut(place).and_then(Value::as_array_mut);
        ends.into_iter().for_each(|ends| ends.push(end.clone()));
    };
    add("/default_values/end_keys");
    add("/end_keys");
    for index in 0..2 {
        add(&format!("/profiles/{index}/values/end_keys"));
    }
    MemoryFile::holding(stored).with_kept(memory.kept().unwrap())
}

/// Everything of the settings a workflow is made of, for comparing two
/// states of them.
fn state_of(memory: &MemoryFile) -> Value {
    serde_json::to_value(crate::settings::load(memory)).unwrap()
}

// ---- What is kept, and offered ----------------------------------------------

#[test]
fn a_workflow_nobody_changed_has_nothing_to_bring_back() {
    let memory = with_profile();
    for memory in [&memory, &restarted(&memory)] {
        assert_eq!(offered(memory, &Scope::Defaults), None);
        assert_eq!(offered(memory, &profile_scope()), None);
    }
    // A change of anything else keeps none either.
    crate::settings::update(&memory, |settings| {
        settings.audio_feedback = !settings.audio_feedback;
        Ok(())
    })
    .unwrap();
    assert_eq!(offered(&memory, &Scope::Defaults), None);
}

#[test]
fn the_state_before_the_last_change_comes_back_after_a_restart() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    hold_ms(&memory, &Scope::Defaults, 700);
    let before = page_of(&memory, &Scope::Defaults);
    let began = chrono::Utc::now().timestamp_millis();
    edited(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_event", "exit": end.id, "on": "press", "keys": "f5" }),
    );
    let ended = chrono::Utc::now().timestamp_millis();
    let changed = page_of(&memory, &Scope::Defaults);
    assert_ne!(changed.exits, before.exits);

    let memory = restarted(&memory);
    let previous = offered(&memory, &Scope::Defaults).expect("the state before the change");
    let at = previous.at_ms.expect("its time");
    assert!((began..=ended).contains(&at), "{began} {at} {ended}");
    assert_eq!(previous.blocked, None);
    assert_eq!(previous.missing, []);
    // The keys of both: the one the end had, and the one it has.
    let keys = &previous.changes.keys;
    assert!(keys.contains(&"f5".to_string()), "{keys:?}");
    assert!(keys.contains(end.keys.as_ref().unwrap()), "{keys:?}");
    assert_eq!(previous.changes.hold_ms, None);
    assert_eq!(previous.changes.mode, None);
    assert!(!previous.changes.otherwise);

    let undo = brought_back(&memory, &Scope::Defaults).unwrap();
    let now = page_of(&memory, &Scope::Defaults);
    assert_eq!(now.exits, before.exits);
    assert_eq!(now.hold_ms, 700);
    assert!(now.runs);

    // The state it replaced isn't lost: it is the previous one now, also
    // after another restart …
    let again = restarted(&memory);
    brought_back(&again, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&again, &Scope::Defaults).exits, changed.exits);
    // … and the page's undo brings it back too, and leaves the state that
    // was brought back to be brought back again.
    taken_back(&memory, &undo);
    assert_eq!(page_of(&memory, &Scope::Defaults).exits, changed.exits);
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&memory, &Scope::Defaults).exits, before.exits);
}

#[test]
fn a_change_taken_back_leaves_the_state_before_the_change_before_it() {
    let memory = fresh();
    let first = page_of(&memory, &Scope::Defaults);
    // The only change, taken back: nothing is left to bring back.
    let done = hold_ms(&memory, &Scope::Defaults, 700);
    assert!(offered(&memory, &Scope::Defaults).is_some());
    edited(&memory, &Scope::Defaults, done.undo.unwrap());
    assert_eq!(offered(&memory, &Scope::Defaults), None);
    // Of two changes the second.
    hold_ms(&memory, &Scope::Defaults, 700);
    let second = hold_ms(&memory, &Scope::Defaults, 900);
    edited(&memory, &Scope::Defaults, second.undo.unwrap());
    let memory = restarted(&memory);
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.hold_ms, Some(first.hold_ms));
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&memory, &Scope::Defaults).hold_ms, first.hold_ms);
}

#[test]
fn a_template_and_its_undo_leave_what_a_change_and_its_undo_do() {
    let memory = fresh();
    let before = state_of(&memory);
    let apply = |memory: &MemoryFile| {
        let mut undo = None;
        crate::settings::update(memory, |settings| {
            undo = Some(apply_template(
                settings,
                &Scope::Defaults,
                crate::workflow::templates::Template::SeparateKeys,
                platform(),
            )?);
            Ok(())
        })
        .unwrap();
        undo.unwrap()
    };
    let undo = apply(&memory);
    taken_back(&memory, &undo);
    assert_eq!(offered(&memory, &Scope::Defaults), None);
    apply(&memory);
    let memory = restarted(&memory);
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(state_of(&memory), before);
}

#[test]
fn a_template_taken_back_in_a_profile_that_follows_leaves_nothing_behind() {
    let memory = with_profile();
    let before = state_of(&memory);
    let mut undo = None;
    crate::settings::update(&memory, |settings| {
        undo = Some(apply_template(
            settings,
            &profile_scope(),
            crate::workflow::templates::Template::OneKeyAsSpoken,
            platform(),
        )?);
        Ok(())
    })
    .unwrap();
    taken_back(&memory, &undo.unwrap());
    assert_eq!(state_of(&memory), before);
    assert_eq!(offered(&restarted(&memory), &profile_scope()), None);
}

#[test]
fn a_profile_brought_back_to_the_defaults_and_undone_has_its_own_again() {
    let memory = with_profile();
    hold_ms(&memory, &profile_scope(), 700);
    let own = state_of(&memory);
    let undo = brought_back(&memory, &profile_scope()).unwrap();
    assert_ne!(state_of(&memory), own);
    taken_back(&memory, &undo);
    assert_eq!(state_of(&memory), own);
    // And the other way round: its own brought back, then undone.
    brought_back(&memory, &profile_scope()).unwrap();
    let follows = state_of(&memory);
    let undo = brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(state_of(&memory), own);
    taken_back(&memory, &undo);
    assert_eq!(state_of(&memory), follows);
}

#[test]
fn the_starting_picture_loses_nothing() {
    let memory = with_profile();
    end_in_the_list(&memory, &Scope::Defaults, "end_1795307930035", "f6");
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    hold_ms(&memory, &profile_scope(), 700);
    let before = state_of(&memory);
    for scope in [profile_scope(), Scope::Defaults] {
        started_over(&memory, &scope);
    }
    let memory = restarted(&memory);
    assert_eq!(page_of(&memory, &profile_scope()).own_entries, 0);
    for scope in [Scope::Defaults, profile_scope()] {
        brought_back(&memory, &scope).unwrap();
    }
    assert_eq!(state_of(&memory), before);
}

#[test]
fn a_key_written_into_the_lists_comes_back_with_them() {
    let memory = fresh();
    end_in_the_list(&memory, &Scope::Defaults, "end_1795307930035", "f6");
    let before = state_of(&memory);
    let f6 = page_of(&memory, &Scope::Defaults)
        .exits
        .into_iter()
        .filter(|exit| exit.keys.as_deref() == Some("f6"))
        .map(|exit| json!({ "op": "remove_exit", "exit": exit.id }))
        .collect::<Vec<_>>();
    edited(
        &memory,
        &Scope::Defaults,
        json!({ "op": "several", "edits": f6 }),
    );
    let ends = |memory: &MemoryFile| {
        crate::profiles::default_values(&crate::settings::load(memory))
            .end_keys
            .len()
    };
    let memory = restarted(&memory);
    let without = ends(&memory);
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(ends(&memory), without + 1);
    assert_eq!(state_of(&memory), before);
}

#[test]
fn another_choice_of_when_to_post_process_is_a_change_too() {
    let memory = on_request();
    let mode = |memory: &MemoryFile| {
        crate::profiles::default_values(&crate::settings::load(memory)).post_process_mode
    };
    let before = mode(&memory);
    let set = |mode: PostProcessMode| {
        crate::settings::update(&memory, |settings| {
            crate::profile_layers::set_value(
                settings,
                &Scope::Defaults,
                "post_process_mode",
                serde_json::to_value(mode).unwrap(),
            )
        })
        .unwrap();
    };
    assert_ne!(before, PostProcessMode::Never);
    set(PostProcessMode::Never);
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.mode, Some(before));
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(mode(&memory), before);
}

#[test]
fn no_more_than_a_few_states_are_kept_and_the_newest_is_offered() {
    let memory = fresh();
    for ms in (400..=1500).step_by(100) {
        hold_ms(&memory, &Scope::Defaults, ms);
    }
    let kept = crate::settings::kept_workflows(&memory).unwrap();
    assert_eq!(kept.layers["default"].before.len(), STATES_KEPT);
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.hold_ms, Some(1400));
}

// ---- Per profile --------------------------------------------------------------

#[test]
fn a_profile_that_got_a_workflow_of_its_own_follows_the_defaults_again() {
    let memory = with_profile();
    let before = state_of(&memory);
    hold_ms(&memory, &profile_scope(), 700);
    let memory = restarted(&memory);
    assert_eq!(
        offered(&memory, &Scope::Defaults),
        None,
        "their own is as it was"
    );
    let previous = offered(&memory, &profile_scope()).unwrap();
    assert!(previous.changes.follows_again);
    brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(state_of(&memory), before);
    // The profile's own is kept in its place.
    let previous = offered(&restarted(&memory), &profile_scope()).unwrap();
    assert!(!previous.changes.follows_again);
    assert_eq!(previous.changes.hold_ms, Some(700));
}

#[test]
fn a_change_in_the_defaults_is_theirs_and_not_a_following_profile_s() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 700);
    let memory = restarted(&memory);
    assert_eq!(offered(&memory, &profile_scope()), None);
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(
        page_of(&memory, &profile_scope()).hold_ms,
        page_of(&fresh(), &Scope::Defaults).hold_ms
    );
}

#[test]
fn a_profile_s_state_comes_back_as_it_stood_also_after_the_defaults_changed() {
    let memory = with_profile();
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let before = page_of(&memory, &profile_scope()).exits;
    // Its other ends are the defaults', which get one more, and so does it.
    end_in_the_list(&memory, &Scope::Defaults, "end_1795307930035", "f6");
    let defaults = page_of(&memory, &Scope::Defaults).exits;
    let on_f6 =
        |exits: &[EditableExit]| exits.iter().any(|exit| exit.keys.as_deref() == Some("f6"));
    assert!(on_f6(&page_of(&memory, &profile_scope()).exits));
    let memory = restarted(&memory);
    brought_back(&memory, &profile_scope()).unwrap();
    // The end of the defaults isn't its own: it is switched off in it.
    let memory = restarted(&memory);
    assert_eq!(page_of(&memory, &profile_scope()).exits, before);
    assert_eq!(page_of(&memory, &Scope::Defaults).exits, defaults);
    assert!(on_f6(&defaults));
}

#[test]
fn bringing_back_the_defaults_goes_into_a_profile_s_changed_workflow() {
    let memory = with_profile();
    end_in_the_list(&memory, &Scope::Defaults, "end_1795307930035", "f6");
    // The profile's own workflow, beside the defaults' lists.
    hold_ms(&memory, &profile_scope(), 700);
    let settings = crate::settings::load(&memory);
    let kept = crate::settings::kept_workflows(&memory);
    let planned = |state: String| {
        [PlannedChange::RestorePrevious {
            scope: Scope::Defaults,
            state,
        }]
    };
    let state = offered(&memory, &Scope::Defaults).unwrap().id;
    let replaced = replaced_by(&settings, kept.as_ref(), &planned(state), platform());
    assert!(replaced.is_empty(), "{replaced:?}");
    assert_eq!(replaced.carried, [PROFILE]);
    // One that isn't there any more changes nothing.
    let replaced = replaced_by(
        &settings,
        kept.as_ref(),
        &planned("gone".into()),
        platform(),
    );
    assert!(replaced.is_empty() && replaced.carried.is_empty());
}

// ---- What can't come back, and what is missing --------------------------------

/// Holds that what is offered can't be brought back, for `code`, and that
/// trying changes nothing.
fn blocked_for(memory: &MemoryFile, scope: &Scope, code: &str) -> PreviousWorkflow {
    let previous = offered(memory, scope).expect("offered with its reason");
    let blocked = previous.blocked.clone().expect("a reason");
    assert!(blocked.starts_with(code), "{blocked}");
    let before = (memory.stored(), memory.kept());
    assert_eq!(brought_back(memory, scope).unwrap_err(), blocked);
    assert_eq!((memory.stored(), memory.kept()), before);
    previous
}

#[test]
fn a_state_whose_key_another_shortcut_has_by_now_isnt_brought_back() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let done = edited(&memory, &Scope::Defaults, end_on(&end, "ctrl+f9"));
    assert_eq!(done.told, Told::Changed);
    let gone: Vec<Value> = page_of(&memory, &Scope::Defaults)
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+f9"))
        .map(|exit| json!({ "op": "remove_exit", "exit": exit.id }))
        .collect();
    edited(
        &memory,
        &Scope::Defaults,
        json!({ "op": "several", "edits": gone }),
    );
    crate::settings::update(&memory, |settings| {
        settings
            .bindings
            .get_mut(crate::app_keys::PASTE_LAST_BINDING)
            .unwrap()
            .current_binding = "ctrl+f9".to_string();
        Ok(())
    })
    .unwrap();
    blocked_for(
        &restarted(&memory),
        &Scope::Defaults,
        &format!("key-of-shortcut:{}:", crate::app_keys::PASTE_LAST_BINDING),
    );
}

#[test]
fn a_state_with_a_key_the_keyboard_library_doesnt_take_isnt_brought_back() {
    let memory = fresh();
    let library = |library: KeyboardImplementation| {
        crate::settings::update(&memory, |settings| {
            settings.keyboard_implementation = library;
            Ok(())
        })
        .unwrap();
    };
    library(KeyboardImplementation::HandyKeys);
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    edited(&memory, &Scope::Defaults, end_on(&end, "fn+f9"));
    let gone: Vec<Value> = page_of(&memory, &Scope::Defaults)
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some("fn+f9"))
        .map(|exit| json!({ "op": "remove_exit", "exit": exit.id }))
        .collect();
    edited(
        &memory,
        &Scope::Defaults,
        json!({ "op": "several", "edits": gone }),
    );
    library(KeyboardImplementation::Tauri);
    blocked_for(
        &restarted(&memory),
        &Scope::Defaults,
        "previous-key-not-taken:fn+f9",
    );
}

#[test]
fn a_state_a_newer_version_wrote_isnt_brought_back_and_breaks_nothing() {
    let memory = fresh();
    hold_ms(&memory, &Scope::Defaults, 700);
    let mut kept = memory.kept().unwrap();
    kept["layers"]["default"]["before"][0]["state"]["workflow"] =
        json!({ "format": 2, "circles": [{ "nr": 7 }] });
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    let previous = blocked_for(&memory, &Scope::Defaults, "previous-of-a-newer-version");
    assert!(previous.changes.otherwise);
}

#[test]
fn files_of_before_and_of_a_newer_version_read_without_an_error() {
    let memory = fresh();
    hold_ms(&memory, &Scope::Defaults, 700);
    let (stored, kept) = (memory.stored().unwrap(), memory.kept().unwrap());
    let state = kept["layers"]["default"]["before"][0].clone();
    let layer_with = |change: &dyn Fn(&mut Value)| {
        let mut kept = kept.clone();
        change(&mut kept["layers"]["default"]);
        kept
    };
    // From before states were kept, and what a newer version may write.
    let nothing = [
        layer_with(&|layer| {
            layer.as_object_mut().unwrap().remove("before");
        }),
        layer_with(&|layer| layer["before"] = json!("another form")),
        layer_with(&|layer| layer["before"] = json!([7, { "another": "form" }])),
        layer_with(&|layer| layer["before"] = json!([{ "state": { "lists": [1] } }])),
        layer_with(&|layer| {
            layer["before"] = json!([]);
            layer["earlier"] = json!("another form");
            layer["older"] = json!({ "another": "form" });
        }),
        json!({ "format": 2, "layers": [] }),
        json!("no object"),
    ];
    for kept in nothing {
        let memory = MemoryFile::holding(stored.clone()).with_kept(kept.clone());
        assert_eq!(offered(&memory, &Scope::Defaults), None, "{kept}");
        // The workflow stays, and the next change is kept as ever.
        assert_eq!(page_of(&memory, &Scope::Defaults).hold_ms, 700, "{kept}");
        hold_ms(&memory, &Scope::Defaults, 800);
        let previous = offered(&memory, &Scope::Defaults).unwrap();
        assert_eq!(previous.changes.hold_ms, Some(700), "{kept}");
    }
    // One entry it can't read takes no other away.
    let kept = layer_with(&|layer| layer["before"] = json!([{ "another": "form" }, state]));
    let memory = MemoryFile::holding(stored).with_kept(kept);
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_ne!(page_of(&memory, &Scope::Defaults).hold_ms, 700);
}

#[test]
fn a_workflow_kept_without_its_time_by_an_older_version_comes_back_too() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    edited(&memory, &Scope::Defaults, end_on(&end, "ctrl+f9"));
    let changed = page_of(&memory, &Scope::Defaults);
    // The lists replaced it, as an older version kept it: the workflow
    // alone, without a time.
    let memory = end_by_an_older_app(&memory, "end_1795307930035", "f6");
    let _ = crate::settings::load(&memory);
    let mut kept = memory.kept().unwrap();
    let layer = kept["layers"]["default"].as_object_mut().unwrap();
    layer.remove("before");
    let earlier = layer["earlier"].as_object_mut().unwrap();
    earlier.remove("at_ms");
    earlier.insert("told".to_string(), json!(false));
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.at_ms, None);
    assert_eq!(previous.blocked, None);
    brought_back(&memory, &Scope::Defaults).unwrap();
    let now = page_of(&memory, &Scope::Defaults);
    assert_eq!(now.exits, changed.exits);
    assert!(now.runs);
}

#[test]
fn what_a_step_names_and_isnt_there_any_more_is_said_before() {
    let memory = on_request();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let prompt = crate::settings::load(&memory).post_process_prompts[0]
        .id
        .clone();
    let mut steps: Vec<Value> = end.steps.as_array().unwrap().clone();
    steps.retain(|step| step["do"] != json!("post_process") && step["do"] != json!("check_names"));
    let recognize = steps
        .iter()
        .position(|step| step["do"] == json!("recognize"))
        .unwrap();
    steps[recognize]["values"] = json!({ "selected_model": "my-finetune.gguf" });
    steps.insert(
        recognize + 1,
        json!({
            "do": "post_process",
            "prompt_id": prompt,
            "values": { "post_process_provider_id": "custom_gone" },
        }),
    );
    edited(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps }),
    );
    let with_steps = page_of(&memory, &Scope::Defaults);
    assert!(with_steps.runs);
    hold_ms(&memory, &Scope::Defaults, 700);
    crate::settings::update(&memory, |settings| {
        settings
            .post_process_prompts
            .retain(|known| known.id != prompt);
        Ok(())
    })
    .unwrap();
    let memory = restarted(&memory);
    let settings = crate::settings::load(&memory);
    let kept = crate::settings::kept_workflows(&memory);
    let previous = |usable: bool| {
        previous::previous(
            &settings,
            kept.as_ref(),
            &Scope::Defaults,
            platform(),
            &|id| SpeechModelHere {
                name: Some(id.to_string()),
                usable,
            },
        )
        .unwrap()
    };
    let part = |kind, name: Option<&str>| MissingPart {
        kind,
        name: name.map(str::to_string),
    };
    assert_eq!(
        previous(false).missing,
        [
            part(MissingKind::SpeechModel, Some("my-finetune.gguf")),
            part(MissingKind::Prompt, None),
            part(MissingKind::Provider, None),
        ]
    );
    assert_eq!(previous(true).missing.len(), 2);
    assert_eq!(previous(false).blocked, None);
    // It comes back whole, with the steps that name them.
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&memory, &Scope::Defaults).exits, with_steps.exits);
}

#[test]
fn a_state_no_longer_previous_isnt_brought_back_in_place_of_another() {
    let memory = fresh();
    hold_ms(&memory, &Scope::Defaults, 700);
    let shown = offered(&memory, &Scope::Defaults).unwrap().id;
    hold_ms(&memory, &Scope::Defaults, 900);
    let kept = crate::settings::kept_workflows(&memory);
    let refused = crate::settings::update_made(&memory, MadeBy::Restored, |settings| {
        previous::restore(
            settings,
            kept.as_ref(),
            &Scope::Defaults,
            &shown,
            platform(),
        )
        .map(|_| ())
    })
    .unwrap_err();
    assert_eq!(refused, "previous-gone");
    assert_eq!(page_of(&memory, &Scope::Defaults).hold_ms, 900);
}

// ---- Beside other things --------------------------------------------------------

#[test]
fn a_name_given_to_an_end_since_stays() {
    // Of a state the lists say all of, and of one a person changed, whose
    // note names its lists.
    for changed_before in [false, true] {
        let memory = fresh();
        if changed_before {
            hold_ms(&memory, &Scope::Defaults, 600);
        }
        let before = page_of(&memory, &Scope::Defaults);
        hold_ms(&memory, &Scope::Defaults, 700);
        crate::settings::update(&memory, |settings| {
            let mut end = crate::profiles::default_values(settings).end_keys[0].clone();
            end.name = "Mail".to_string();
            crate::profile_layers::set_entry(
                settings,
                &Scope::Defaults,
                "end_keys",
                &end.id.clone(),
                serde_json::to_value(end).unwrap(),
            )
        })
        .unwrap();
        let memory = restarted(&memory);
        assert_eq!(offered(&memory, &Scope::Defaults).unwrap().blocked, None);
        brought_back(&memory, &Scope::Defaults).unwrap();
        let settings = crate::settings::load(&memory);
        assert_eq!(page_of(&memory, &Scope::Defaults), before);
        assert_eq!(
            crate::profiles::default_values(&settings).end_keys[0].name,
            "Mail"
        );
    }
}

#[test]
fn a_restart_after_a_change_writes_nothing_more() {
    let memory = with_profile();
    hold_ms(&memory, &profile_scope(), 700);
    brought_back(&memory, &profile_scope()).unwrap();
    let next = MemoryFile::holding(memory.stored().unwrap()).with_kept(memory.kept().unwrap());
    let _ = crate::settings::load(&next);
    assert_eq!(next.writes(), 0);
    assert_eq!(next.kept(), memory.kept());
}

#[test]
fn a_profile_without_a_workflow_of_its_own_leaves_no_empty_one_to_bring_back() {
    let memory = with_profile();
    hold_ms(&memory, &profile_scope(), 700);
    brought_back(&memory, &profile_scope()).unwrap();
    // It gets an end of its own, and with it a workflow of its own again.
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let kept = crate::settings::kept_workflows(&memory).unwrap();
    let layer = &kept.layers[PROFILE];
    assert!(layer
        .earlier
        .iter()
        .chain(&layer.older)
        .all(|earlier| !earlier.workflow.is_null()));
    let previous = offered(&restarted(&memory), &profile_scope()).unwrap();
    assert!(previous.changes.follows_again);
}

#[test]
fn a_recording_that_runs_follows_the_workflow_it_began_with_to_its_end() {
    use crate::workflow::{during_recording, Followed};
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let mut steps = end.steps.clone();
    steps
        .as_array_mut()
        .unwrap()
        .push(json!({ "do": "type_text", "text": "!?" }));
    let kept_by = |memory: &MemoryFile| {
        let settings = crate::settings::load(memory);
        std::sync::Arc::new(crate::workflow::make(
            &values_of(&settings, &Scope::Defaults).unwrap(),
            settings.hold_threshold_ms,
            platform(),
            settings.keyboard_implementation,
        ))
    };
    let before = kept_by(&memory);
    edited(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps }),
    );
    // A recording begins with the changed workflow …
    let began = kept_by(&memory);
    let followed = Followed {
        layer: "default".to_string(),
        kept: began.clone(),
    };
    // … and meanwhile the state before comes back.
    brought_back(&memory, &Scope::Defaults).unwrap();
    let now = kept_by(&memory);
    assert_eq!(now.made.workflow, before.made.workflow);
    assert_ne!(now.made.workflow, began.made.workflow);
    let during = during_recording(Some(&followed), "default", now.clone());
    assert_eq!(during.made.workflow, began.made.workflow);
    // Its end reads the steps it began with, the next one's those of now.
    let choice = began
        .made
        .origins
        .get(&end.id)
        .and_then(|origin| match origin {
            Origin::Ends(choice) => Some(choice.clone()),
            _ => None,
        })
        .unwrap();
    let settings = crate::settings::load(&memory);
    let typed_after = |followed: Option<&Followed>| {
        let snapshot = crate::dictation_snapshot::build_followed(
            crate::dictation_snapshot::SnapshotInputs {
                stored: &settings,
                own_profile: None,
                end: &choice,
                binding_id: "start_key:start",
                transcribed_with_end_values: false,
                streaming: false,
                session: 1,
                cancel_generation: 0,
                collected: &crate::context_collection::NoCollection,
                recording_began_ms: 0,
            },
            followed,
        );
        serde_json::to_string(&snapshot.carried)
            .unwrap()
            .matches("!?")
            .count()
    };
    assert_eq!(typed_after(Some(&followed)), 1);
    assert_eq!(typed_after(None), 0);
    let rest = during_recording(None, "default", now.clone());
    assert_eq!(rest.made.workflow, before.made.workflow);
}

// ---- What is no part of the workflow --------------------------------------------

#[test]
fn a_name_the_starting_picture_took_comes_back_alone_and_beside_a_change() {
    for scope in [profile_scope(), Scope::Defaults] {
        for hold in [None, Some(700)] {
            let memory = with_profile();
            named(&memory, &scope, "Mail");
            if let Some(ms) = hold {
                hold_ms(&memory, &scope, ms);
            }
            let before = state_of(&memory);
            started_over(&memory, &scope);
            assert_eq!(name_of(&memory, &scope), "", "{scope:?} {hold:?}");

            let memory = restarted(&memory);
            let previous = offered(&memory, &scope).expect("the name is kept");
            assert_eq!(previous.changes.names, ["Mail"]);
            assert_eq!(previous.changes.hold_ms, hold);
            assert!(!previous.changes.otherwise);
            let undo = brought_back(&memory, &scope).unwrap();
            // Its own entries too: everything is as it was.
            assert_eq!(state_of(&memory), before, "{scope:?} {hold:?}");
            taken_back(&memory, &undo);
            assert_eq!(name_of(&memory, &scope), "");
            brought_back(&memory, &scope).unwrap();
            assert_eq!(state_of(&memory), before, "{scope:?} {hold:?}");
        }
    }
}

#[test]
fn a_name_given_after_the_starting_picture_stays() {
    for scope in [profile_scope(), Scope::Defaults] {
        let memory = with_profile();
        // The factory's entries, which the starting picture names anew.
        started_over(&memory, &Scope::Defaults);
        named(&memory, &scope, "Mail");
        hold_ms(&memory, &scope, 700);
        started_over(&memory, &scope);
        named(&memory, &scope, "Letter");
        brought_back(&memory, &scope).unwrap();
        assert_eq!(name_of(&memory, &scope), "Letter", "{scope:?}");
        assert_eq!(page_of(&memory, &scope).hold_ms, 700);
    }
}

#[test]
fn a_profile_s_name_comes_back_also_after_the_defaults_named_theirs() {
    let memory = with_profile();
    named(&memory, &profile_scope(), "Mail");
    started_over(&memory, &profile_scope());
    named(&memory, &Scope::Defaults, "Letter");
    assert_eq!(name_of(&memory, &profile_scope()), "Letter");
    brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(name_of(&memory, &profile_scope()), "Mail");
    assert_eq!(name_of(&memory, &Scope::Defaults), "Letter");
}

#[test]
fn a_name_a_template_took_comes_back() {
    let memory = fresh();
    named(&memory, &Scope::Defaults, "Mail");
    let before = state_of(&memory);
    for template in [
        crate::workflow::templates::Template::OneKeyTapPostProcesses,
        crate::workflow::templates::Template::OneKeyAsSpoken,
    ] {
        crate::settings::update_made(&memory, MadeBy::Anew, |settings| {
            apply_template(settings, &Scope::Defaults, template, platform()).map(|_| ())
        })
        .unwrap();
        assert_eq!(
            offered(&memory, &Scope::Defaults).unwrap().changes.names,
            ["Mail"]
        );
        brought_back(&memory, &Scope::Defaults).unwrap();
        assert_eq!(state_of(&memory), before);
    }
}

#[test]
fn naming_a_shortcut_alone_leaves_nothing_to_bring_back() {
    for scope in [profile_scope(), Scope::Defaults] {
        let memory = with_profile();
        named(&memory, &scope, "Mail");
        named(&memory, &scope, "Letter");
        assert_eq!(offered(&memory, &scope), None, "{scope:?}");
    }
}

// ---- The order, and what changes nothing ----------------------------------------

#[test]
fn the_state_before_the_last_change_is_offered_also_after_the_clock_was_set_back() {
    let memory = fresh();
    hold_ms(&memory, &Scope::Defaults, 700);
    let mut kept = memory.kept().unwrap();
    let at = &mut kept["layers"]["default"]["before"][0]["at_ms"];
    *at = json!(at.as_i64().unwrap() + 86_400_000);
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    hold_ms(&memory, &Scope::Defaults, 900);
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.hold_ms, Some(700));
}

#[test]
fn a_workflow_the_lists_replaced_before_the_clock_was_set_back_is_offered() {
    let memory = fresh();
    hold_ms(&memory, &Scope::Defaults, 700);
    let memory = end_by_an_older_app(&memory, "end_1795307930035", "f6");
    let _ = crate::settings::load(&memory);
    let mut kept = memory.kept().unwrap();
    let layer = kept["layers"]["default"].as_object_mut().unwrap();
    let future = chrono::Utc::now().timestamp_millis() + 86_400_000;
    layer["earlier"]["at_ms"] = json!(future);
    for state in layer["before"].as_array_mut().unwrap() {
        state["at_ms"] = json!(future);
    }
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    hold_ms(&memory, &Scope::Defaults, 900);
    // What the lists replaced as a whole, then what the first press replaced,
    // with F6 in its lists, whatever the clock said.
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.hold_ms, Some(700));
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&memory, &Scope::Defaults).hold_ms, 700);
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&memory, &Scope::Defaults).hold_ms, 900);
    let page = page_of(&memory, &Scope::Defaults);
    assert!(page
        .exits
        .iter()
        .any(|exit| exit.keys.as_deref() == Some("f6")));
}

#[test]
fn what_would_change_nothing_isnt_offered_and_hides_nothing() {
    let memory = with_profile();
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let own = offered(&memory, &profile_scope()).unwrap().id;
    let steps: [fn(&mut crate::settings::AppSettings); 3] = [
        |settings| settings.keyboard_implementation = KeyboardImplementation::Tauri,
        |settings| settings.keyboard_implementation = KeyboardImplementation::HandyKeys,
        |settings| settings.hold_threshold_ms += 200,
    ];
    for step in steps {
        crate::settings::update(&memory, |settings| {
            step(settings);
            Ok(())
        })
        .unwrap();
        assert_eq!(offered(&memory, &Scope::Defaults), None);
        assert_eq!(offered(&memory, &profile_scope()).unwrap().id, own);
        let kept = crate::settings::kept_workflows(&memory).unwrap();
        assert_eq!(kept.layers[PROFILE].before.len(), 1);
    }
}

#[test]
fn more_changes_taken_back_than_states_are_kept_leave_none_of_them() {
    let memory = fresh();
    let undos: Vec<Value> = (1..=7)
        .map(|n| {
            hold_ms(&memory, &Scope::Defaults, 300 + n * 100)
                .undo
                .unwrap()
        })
        .collect();
    for undo in undos.into_iter().rev() {
        edited(&memory, &Scope::Defaults, undo);
    }
    assert_eq!(offered(&memory, &Scope::Defaults), None);
}

#[test]
fn a_change_by_hand_to_a_kept_state_and_its_undo_leave_that_state() {
    let memory = fresh();
    for ms in [500, 600, 700] {
        hold_ms(&memory, &Scope::Defaults, ms);
    }
    let by_hand = hold_ms(&memory, &Scope::Defaults, 500);
    edited(&memory, &Scope::Defaults, by_hand.undo.unwrap());
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.hold_ms, Some(600));

    // Changed, brought back, the same change once more, taken back.
    let memory = fresh();
    hold_ms(&memory, &Scope::Defaults, 700);
    brought_back(&memory, &Scope::Defaults).unwrap();
    let again = hold_ms(&memory, &Scope::Defaults, 700);
    edited(&memory, &Scope::Defaults, again.undo.unwrap());
    let previous = offered(&memory, &Scope::Defaults).unwrap();
    assert_eq!(previous.changes.hold_ms, Some(700));
}

#[test]
fn undoing_a_restore_keeps_the_state_s_own_time_and_place() {
    let memory = fresh();
    for ms in [500, 600, 700] {
        hold_ms(&memory, &Scope::Defaults, ms);
    }
    let before = crate::settings::kept_workflows(&memory).unwrap();
    let undo = brought_back(&memory, &Scope::Defaults).unwrap();
    taken_back(&memory, &undo);
    let after = crate::settings::kept_workflows(&memory).unwrap();
    assert_eq!(
        after.layers["default"].before,
        before.layers["default"].before
    );
}

#[test]
fn a_profile_with_a_mode_of_its_own_gets_its_own_workflow_back() {
    let memory = with_profile();
    let mode = crate::profiles::default_values(&crate::settings::load(&memory)).post_process_mode;
    crate::settings::update(&memory, |settings| {
        let profile = &mut settings.profiles[0];
        profile.own.insert("post_process_mode".to_string());
        profile.values.post_process_mode = mode;
        Ok(())
    })
    .unwrap();
    hold_ms(&memory, &profile_scope(), 700);
    hold_ms(&memory, &Scope::Defaults, 900);
    started_over(&memory, &profile_scope());
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 900);
    brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
}

#[test]
fn a_profile_s_changed_workflow_like_the_defaults_is_kept_with_its_lists() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 700);
    hold_ms(&memory, &profile_scope(), 800);
    hold_ms(&memory, &profile_scope(), 700);
    started_over(&memory, &profile_scope());
    hold_ms(&memory, &Scope::Defaults, 900);
    let previous = offered(&memory, &profile_scope()).unwrap();
    assert_eq!(previous.blocked, None);
    assert_eq!(previous.changes.hold_ms, Some(700));
    brought_back(&memory, &profile_scope()).unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
}

#[test]
fn undoing_a_restore_of_the_defaults_leaves_a_profile_its_previous_state() {
    let memory = with_profile();
    let mode = |mode: PostProcessMode| {
        crate::settings::update(&memory, |settings| {
            crate::profile_layers::set_value(
                settings,
                &Scope::Defaults,
                "post_process_mode",
                serde_json::to_value(mode).unwrap(),
            )
        })
        .unwrap();
    };
    mode(PostProcessMode::Never);
    mode(PostProcessMode::Always);
    // An end of its own beside the defaults' mode: bringing back their
    // state changes its workflow too, to one it never had.
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let before = crate::settings::kept_workflows(&memory).unwrap();
    let undo = brought_back(&memory, &Scope::Defaults).unwrap();
    taken_back(&memory, &undo);
    let after = crate::settings::kept_workflows(&memory).unwrap();
    for layer in ["default", PROFILE] {
        assert_eq!(
            after.layers[layer].before.len(),
            before.layers[layer].before.len(),
            "{layer}"
        );
        assert_eq!(
            after.layers[layer].before, before.layers[layer].before,
            "{layer}"
        );
    }
}

#[test]
fn undoing_a_restore_of_the_defaults_leaves_a_profile_what_it_switched_off() {
    let memory = with_profile();
    hold_ms(&memory, &profile_scope(), 700);
    started_over(&memory, &Scope::Defaults);
    // It holds the ends of then as its own, and the defaults' switched off.
    let profile = || crate::settings::load(&memory).profiles[0].clone();
    let before = profile();
    assert!(before.own_entries["end_keys"].off.contains("press"));
    // The defaults have no such end now, and have it again.
    let undo = brought_back(&memory, &Scope::Defaults).unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
    taken_back(&memory, &undo);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
    assert_eq!(profile().own_entries, before.own_entries);
    assert_eq!(profile().values.end_keys, before.values.end_keys);
}

// ---- Undo in a profile that followed the defaults ------------------------------

/// Whether the profile holds a workflow of its own.
fn holds_its_own(memory: &MemoryFile) -> bool {
    crate::settings::load(memory).profiles[0]
        .own
        .contains(crate::profiles::WORKFLOW_FIELD)
}

/// The profile follows the defaults' workflow with nothing of its own: the
/// page says so, a change of theirs reaches it, after a restart too.
fn assert_follows(memory: &MemoryFile) {
    for memory in [&copy_of(memory), &restarted(memory)] {
        assert!(!holds_its_own(memory));
        let settings = crate::settings::load(memory);
        assert!(settings.profiles[0].own_entries.is_empty());
        let shown = crate::workflow::view::view(&settings, &profile_scope(), platform(), false);
        assert!(shown.unwrap().follows_defaults);
        let page = page_of(memory, &profile_scope());
        assert_eq!(page.exits, page_of(memory, &Scope::Defaults).exits);
        hold_ms(memory, &Scope::Defaults, 1900);
        assert_eq!(page_of(memory, &profile_scope()).hold_ms, 1900);
    }
}

/// The same files once more, to change them on trial.
fn copy_of(memory: &MemoryFile) -> MemoryFile {
    let next = MemoryFile::holding(memory.stored().unwrap());
    match memory.kept() {
        Some(kept) => next.with_kept(kept),
        None => next,
    }
}

#[test]
fn a_change_taken_back_in_a_profile_that_followed_changed_defaults_follows_them_again() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    let before = state_of(&memory);
    let undo = hold_ms(&memory, &profile_scope(), 700).undo.unwrap();
    assert!(holds_its_own(&memory));
    edited(&memory, &profile_scope(), undo);
    assert_eq!(state_of(&memory), before);
    assert_eq!(offered(&memory, &profile_scope()), None);
    assert_follows(&memory);
}

#[test]
fn changes_taken_back_one_by_one_follow_the_defaults_again_with_the_last() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    // More than states are kept.
    let undos: Vec<Value> = (1..=7)
        .map(|n| {
            hold_ms(&memory, &profile_scope(), 600 + n * 100)
                .undo
                .unwrap()
        })
        .collect();
    for (left, undo) in undos.into_iter().enumerate().rev() {
        assert!(holds_its_own(&memory));
        edited(&memory, &profile_scope(), undo);
        let hold = 600 + u32::try_from(left).unwrap() * 100;
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, hold);
    }
    assert_eq!(offered(&memory, &profile_scope()), None);
    assert_follows(&memory);
}

#[test]
fn a_change_taken_back_after_the_previous_state_and_its_undo_follows_the_defaults_again() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    let first = hold_ms(&memory, &profile_scope(), 700).undo.unwrap();
    let restored = brought_back(&memory, &profile_scope()).unwrap();
    assert_follows(&memory);
    taken_back(&memory, &restored);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
    assert!(holds_its_own(&memory));
    edited(&memory, &profile_scope(), first);
    assert_eq!(offered(&memory, &profile_scope()), None);
    assert_follows(&memory);
}

#[test]
fn a_change_taken_back_takes_the_defaults_workflow_of_now() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    let undo = hold_ms(&memory, &profile_scope(), 700).undo.unwrap();
    hold_ms(&memory, &Scope::Defaults, 800);
    edited(&memory, &profile_scope(), undo);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 800);
    assert_follows(&memory);
}

#[test]
fn a_change_taken_back_leaves_a_profile_the_workflow_it_had_of_its_own() {
    // Another one than the defaults', and one just like theirs.
    for own in [700, 600] {
        let memory = with_profile();
        hold_ms(&memory, &Scope::Defaults, 600);
        hold_ms(&memory, &profile_scope(), 650);
        hold_ms(&memory, &profile_scope(), own);
        let undo = hold_ms(&memory, &profile_scope(), 800).undo.unwrap();
        edited(&memory, &profile_scope(), undo);
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, own);
        assert!(holds_its_own(&memory));
        hold_ms(&memory, &Scope::Defaults, 900);
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, own);
    }
}

/// An end shortcut on F6 in the defaults, which the profile follows.
const F6_END: &str = "end_1795307930035";

/// Renames F6 in every exit of the profile, which its lists then say, and
/// gives back the undo.
fn f6_renamed_in_the_profile(memory: &MemoryFile) -> Value {
    let rename = json!({ "op": "rename_key", "from": "f6", "to": "alt+f6" });
    let undo = edited(memory, &profile_scope(), rename).undo.unwrap();
    let profile = crate::settings::load(memory).profiles[0].clone();
    assert!(profile.own_entries["end_keys"].own.contains(F6_END));
    undo
}

#[test]
fn a_key_renamed_and_taken_back_gives_the_defaults_lists_back_too() {
    for changed in [false, true] {
        let memory = with_profile();
        end_in_the_list(&memory, &Scope::Defaults, F6_END, "f6");
        if changed {
            let exits = page_of(&memory, &Scope::Defaults).exits;
            let on_f6 = |exit: &&EditableExit| exit.keys.as_deref() == Some("f6");
            let one = &exits.iter().find(on_f6).unwrap().id;
            edited(
                &memory,
                &Scope::Defaults,
                json!({ "op": "set_event", "exit": one, "on": "press", "keys": "alt+f6" }),
            );
        }
        assert_eq!(page_of(&memory, &Scope::Defaults).changed, changed);
        let before = state_of(&memory);
        let undo = f6_renamed_in_the_profile(&memory);
        edited(&memory, &profile_scope(), undo);
        assert_eq!(state_of(&memory), before, "{changed}");
        assert_follows(&memory);
    }
}

#[test]
fn a_key_renamed_and_taken_back_keeps_a_name_given_to_its_end_since() {
    let memory = with_profile();
    end_in_the_list(&memory, &Scope::Defaults, F6_END, "f6");
    let f6_end = || {
        let ends = crate::settings::load(&memory).profiles[0]
            .values
            .end_keys
            .clone();
        ends.into_iter().find(|end| end.id == F6_END).unwrap()
    };
    let undo = f6_renamed_in_the_profile(&memory);
    let mut end = f6_end();
    end.name = "Mine".to_string();
    crate::settings::update(&memory, |settings| {
        let end = serde_json::to_value(&end).unwrap();
        crate::profile_layers::set_entry(settings, &profile_scope(), "end_keys", F6_END, end)
    })
    .unwrap();
    edited(&memory, &profile_scope(), undo);
    let end = f6_end();
    assert_eq!((end.shortcut.as_str(), end.name.as_str()), ("f6", "Mine"));
}

#[test]
fn a_change_taken_back_keeps_a_name_given_to_an_end_since() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    let undo = hold_ms(&memory, &profile_scope(), 700).undo.unwrap();
    named(&memory, &profile_scope(), "Mine");
    edited(&memory, &profile_scope(), undo);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600);
    assert_eq!(name_of(&memory, &profile_scope()), "Mine");
}

mod following;
mod one_box;
mod typed_meanwhile;
mod typed_taken_off;

/// The numbers the picture calls the states of `scope`'s workflow by, each
/// with its circle and the keys down in it.
fn numbers_shown(memory: &MemoryFile, scope: &Scope) -> Vec<(u32, Vec<String>, u32)> {
    let settings = crate::settings::load(memory);
    let view = crate::workflow::view::view(&settings, scope, platform(), false).unwrap();
    let states = view.diagram.states.into_iter();
    states
        .map(|state| {
            let number = state.number.unwrap_or(state.circle);
            (state.circle, state.held, number)
        })
        .collect()
}

/// Another key into state 1, with a release of its own there, draws that state
/// twice, and the workflow notes which has the number: the state before a
/// further change has it, once it is brought back after a restart, by its undo
/// as well.
#[test]
fn a_state_brought_back_has_the_numbers_it_was_shown_with() {
    let check = || {
        for scope in [Scope::Defaults, profile_scope()] {
            let memory = memory_as_stored();
            let settings = crate::settings::load(&memory);
            let workflow = values_of(&settings, &scope).unwrap().workflow.unwrap();
            let exits = workflow["exits"].as_array().unwrap();
            let too = |on: &str, end: &str| {
                let mut exits = exits.iter();
                let like = exits.find(|exit| exit["on"] == on && exit[end] == 1);
                let like = like.unwrap();
                json!({ "op": "add_exit", "from": { "circle": like["from"] }, "on": on,
                    "keys": "ctrl+f9", "to": { "circle": like["to"] },
                    "steps": like["steps"], "like": like["id"] })
            };
            let first = numbers_shown(&memory, &scope);
            let change = json!({ "op": "several",
                "edits": [too("press", "to"), too("release", "from")] });
            let undo = edited(&memory, &scope, change).undo.unwrap();
            let shown = numbers_shown(&memory, &scope);
            assert!(shown.len() > 1 && shown[1] == first[1], "{shown:?}");
            assert!(shown.iter().filter(|state| state.0 == 1).count() > 1);
            let memory = restarted(&memory);
            assert_eq!(numbers_shown(&memory, &scope), shown);
            started_over(&memory, &scope);
            assert_ne!(numbers_shown(&memory, &scope), shown);
            let memory = restarted(&memory);
            brought_back(&memory, &scope).unwrap();
            let memory = restarted(&memory);
            assert_eq!(numbers_shown(&memory, &scope), shown);
            edited(&memory, &scope, undo);
            assert_eq!(numbers_shown(&memory, &scope), first);
        }
    };
    crate::workflow::complete::testing::switched_on(check);
    crate::workflow::complete::testing::switched_off(check);
}

/// The state a spoken instruction runs on in once its key is up, of the page's
/// workflow in `scope`.
fn while_instructing(memory: &MemoryFile, scope: &Scope) -> u32 {
    let exits = page_of(memory, scope).exits;
    let begins = |exit: &&EditableExit| exit.steps.to_string().contains("start_instruction");
    let begins = exits.iter().find(begins).unwrap();
    let up = |exit: &&EditableExit| {
        exit.from == begins.to && exit.on == "release" && exit.keys == begins.keys
    };
    exits.iter().find(up).unwrap().to
}

/// A new way into the state an instruction runs on in, without a recording: its
/// exits do what they did, so only the new key is named, also by the state
/// before it is taken away again.
#[test]
fn a_new_way_into_a_state_changes_the_new_key_alone() {
    let check = || {
        for scope in [Scope::Defaults, profile_scope()] {
            let memory = memory_as_stored();
            let state = while_instructing(&memory, &scope);
            let exits = page_of(&memory, &scope).exits;
            let there = exits.iter().filter(|exit| exit.from == state);
            assert!(there.count() > 1, "setup: several keys do something there");
            let way = json!({ "op": "add_exit", "from": { "circle": 0 }, "on": "press",
                "keys": "ctrl+f9", "to": { "circle": state }, "steps": [], "like": null });
            edited(&memory, &scope, way);
            let changes = || offered(&memory, &scope).unwrap().changes;
            let is_named_alone = |changes: WorkflowChanges| {
                assert_eq!(changes.keys, ["ctrl+f9"]);
                assert!(!changes.commands && !changes.otherwise);
            };
            is_named_alone(changes());
            let exits = page_of(&memory, &scope).exits;
            let way = exits
                .iter()
                .find(|exit| exit.keys.as_deref() == Some("ctrl+f9"));
            edited(
                &memory,
                &scope,
                json!({ "op": "remove_exit", "exit": way.unwrap().id }),
            );
            is_named_alone(changes());
        }
    };
    for system in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        crate::settings::on_system(system, || {
            crate::workflow::complete::testing::switched_on(check);
        });
    }
}

/// The values of a layer whose workflow is `exits`.
fn with_exits(exits: &[(&str, u32, &str, u32, &str)]) -> ProfileValues {
    let exits = exits.iter().map(|(on, from, keys, to, does)| {
        let steps: Vec<Value> = does
            .split_whitespace()
            .map(|does| json!({ "do": does }))
            .collect();
        json!({ "id": format!("{from} {on} {keys}"), "from": from, "on": on, "keys": keys,
            "to": to, "steps": steps })
    });
    let mut workflow = crate::workflow::model::Workflow::new(300).to_json();
    workflow["exits"] = exits.collect();
    let settings = crate::settings::load(&MemoryFile::default());
    ProfileValues {
        workflow: Some(workflow),
        ..ProfileValues::from_settings(&settings)
    }
}

/// F5 dictates, F6 ends it and F7 types, in state 1 where it runs.
const DICTATES: [(&str, u32, &str, u32, &str); 3] = [
    ("press", 0, "f5", 1, "start_recording"),
    ("press", 1, "f6", 0, "stop_recording recognize insert"),
    ("press", 1, "f7", 1, "clipboard"),
];

/// Which exits are the same is told by what each does and where: another
/// recording on every way there is another place, and of two that do the same
/// one gone is told.
#[test]
fn an_exit_is_the_same_where_a_recording_it_stood_in_is_left() {
    let keys = |now: &[_], then: &[_]| {
        let changes = previous::changes(&with_exits(now), &with_exits(then));
        assert_eq!(
            previous::changes(&with_exits(now), &with_exits(now)).keys,
            [""; 0]
        );
        changes.keys
    };
    // The new way is found first.
    let instructs = [&[("press", 0, "f8", 1, "start_instruction")][..], &DICTATES].concat();
    assert_eq!(keys(&instructs, &DICTATES), ["f8"]);
    assert_eq!(keys(&DICTATES, &instructs), ["f8"]);
    // With the instruction alone they stand in no recording they stood in.
    let spoken = [&instructs[..1], &DICTATES[1..]].concat();
    assert_eq!(keys(&spoken, &DICTATES), ["f5", "f6", "f7", "f8"]);
    // F7 in a second state, come to with a text recording and with none.
    let second = [
        ("press", 1, "f9", 2, ""),
        ("press", 0, "f10", 2, ""),
        ("press", 2, "f7", 1, "clipboard"),
    ];
    let second = [&DICTATES[..], &second].concat();
    assert_eq!(keys(&second, &second[..5]), ["f7"]);
    assert_eq!(keys(&second[..5], &second), ["f7"]);
}

/// What the page says of a profile's change that goes when it follows the
/// defaults again: F7 does there what it did before, though a new way leads into
/// its state.
#[test]
fn a_key_that_does_what_it_did_is_no_change_beside_a_new_way() {
    let was = with_exits(&DICTATES);
    let mut own = DICTATES;
    own[2].4 = "insert";
    let now = with_exits(&own);
    let then = with_exits(&[&[("press", 0, "f8", 1, "")][..], &DICTATES].concat());
    let changes = previous::changes(&now, &then);
    assert_eq!(changes.keys, ["f8", "f7"]);
    let left = previous::but_what_stays(changes, [&was, &now, &then]).unwrap();
    assert_eq!(left.keys, ["f8"]);
}

/// Settings of a new installation with one profile, as they are stored.
fn memory_as_stored() -> MemoryFile {
    let mut settings = crate::settings::load(&MemoryFile::default());
    let mut profile = crate::profiles::profile_for_test(&settings, PROFILE, "Work", |_| {});
    profile.own.clear();
    settings.profiles.push(profile);
    let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
    let _ = crate::settings::load(&memory);
    memory
}
