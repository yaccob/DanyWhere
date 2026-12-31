//! "Undo" on the page Workflow and when a dictation is post-processed: a
//! workflow of before comes back only where the choice it was made with is
//! in force, in the defaults and in a profile, so that no end sends a
//! dictation to a language model which the button "Post Processing" keeps
//! from it. The window may ask for one before it has read the choice.

use super::*;
use crate::dictation_snapshot::{carried_post_processes, wants_post_processing};
use crate::end_keys::EndChoice;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::AppSettings;
use crate::workflow::planned::{replaced_by, PlannedChange};
use crate::workflow::templates::Template;

const MODE: &str = "post_process_mode";
const MODES: [&str; 3] = ["never", "with_instruction_key", "always"];
const LAYERS: [&str; 2] = [DEFAULT_PROFILE_ID, PROFILE];

/// What is taken back.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Changed {
    Key,
    KeyThenHoldTime,
    Template,
    PreviousState,
}

const CHANGES: [Changed; 4] = [
    Changed::Key,
    Changed::KeyThenHoldTime,
    Changed::Template,
    Changed::PreviousState,
];

fn scope_of(id: &str) -> Scope {
    match id {
        DEFAULT_PROFILE_ID => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

fn mode_in(memory: &MemoryFile, id: &str) -> String {
    let values = values_of(&crate::settings::load(memory), &scope_of(id)).unwrap();
    let mode = serde_json::to_value(values.post_process_mode).unwrap();
    mode.as_str().unwrap().to_string()
}

/// Every pair of two different choices.
fn pairs() -> impl Iterator<Item = (&'static str, &'static str)> {
    let all = MODES
        .into_iter()
        .flat_map(|a| MODES.into_iter().map(move |b| (a, b)));
    all.filter(|(a, b)| a != b)
}

/// The ends without an instruction that send a dictation to a language
/// model, in either layer, though its choice and the end's box don't.
fn sent_against_the_choice(memory: &MemoryFile) -> Vec<String> {
    let settings = crate::settings::load(memory);
    LAYERS
        .iter()
        .flat_map(|id| sent_in(&settings, id))
        .collect()
}

fn sent_in(settings: &AppSettings, id: &str) -> Vec<String> {
    let values = values_of(settings, &scope_of(id)).unwrap();
    let followed = crate::workflow::stored::followed(settings, values.clone());
    let taps = values.end_keys.iter();
    let taps = taps.map(|end| (EndChoice::Key(end.id.clone()), end));
    let holds = values.hold_keys.iter();
    let holds = holds.map(|end| (EndChoice::Held(end.id.clone()), end));
    let mut sent = Vec::new();
    for (choice, end) in taps.chain(holds) {
        let steps = crate::workflow::stored::end_steps(
            &followed,
            &choice,
            false,
            settings.hold_threshold_ms,
            platform(),
            settings.keyboard_implementation,
        );
        let goes = match steps {
            Some(steps) => carried_post_processes(&steps.steps, &values),
            None => wants_post_processing(&values, false, end.post_processes),
        };
        if goes && !values.post_process_mode.post_processes(end.post_processes) {
            sent.push(format!("{id} {choice:?}"));
        }
    }
    sent
}

/// Chooses `mode` in layer `id`, as the button does; answers what takes
/// that back. The button must offer it.
fn choose(memory: &MemoryFile, id: &str, mode: &str) -> Value {
    choice_taken(memory, id, mode).unwrap_or_else(|| panic!("{mode} isn't offered in {id}"))
}

/// [`choose`]; `None`, and nothing chosen, where a workflow changed by hand
/// can't take the choice.
fn choice_taken(memory: &MemoryFile, id: &str, mode: &str) -> Option<Value> {
    let scope = scope_of(id);
    let planned = PlannedChange::SetValue {
        scope: scope.clone(),
        field: MODE.to_string(),
        value: json!(mode),
    };
    let kept = crate::settings::kept_workflows(memory);
    let settings = crate::settings::load(memory);
    let undo = replaced_by(&settings, kept.as_ref(), &[planned], platform()).undo;
    let done = crate::settings::update(memory, |settings| {
        crate::profile_layers::set_value(settings, &scope, MODE, json!(mode))
    });
    match done {
        Ok(_) => Some(undo),
        Err(code) => {
            assert!(code.starts_with(crate::workflow::stored::STAYS), "{code}");
            None
        }
    }
}

/// "Use as Default" of the profile's choice.
fn as_default(memory: &MemoryFile) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::adopt_as_default(settings, PROFILE, MODE)
    })
    .unwrap();
}

fn template(memory: &MemoryFile, id: &str) -> Value {
    let mut undo = None;
    crate::settings::update_made(memory, MadeBy::Anew, |settings| {
        let template = Template::SeparateKeys;
        undo = Some(apply_template(
            settings,
            &scope_of(id),
            template,
            platform(),
        )?);
        Ok(())
    })
    .unwrap();
    undo.unwrap()
}

/// Makes the change in layer `id`; answers what takes it back.
fn change(memory: &MemoryFile, id: &str, changed: Changed) -> Value {
    let scope = scope_of(id);
    let edit = |edit: Value| edited(memory, &scope, edit).undo.unwrap();
    match changed {
        Changed::Key => edit(renamed("f6", "f9")),
        Changed::KeyThenHoldTime => {
            edit(renamed("f6", "f9"));
            edit(json!({ "op": "set_hold_ms", "ms": 600 }))
        }
        Changed::Template => template(memory, id),
        Changed::PreviousState => {
            edit(renamed("f6", "f9"));
            template(memory, id);
            let state = offered(memory, &scope).unwrap().id;
            let mut undo = None;
            crate::settings::update_made(memory, MadeBy::Restored, |settings| {
                let kept = crate::settings::kept_workflows(memory);
                let kept = kept.as_ref();
                undo = Some(previous::restore(
                    settings,
                    kept,
                    &scope,
                    &state,
                    platform(),
                )?);
                Ok(())
            })
            .unwrap();
            undo.unwrap()
        }
    }
}

/// The window's "Undo" in layer `id`.
fn undone(memory: &MemoryFile, id: &str, undo: &Value) -> Result<(), String> {
    let edit = undo.get("op").is_some();
    crate::settings::update_made(memory, MadeBy::TakenBack, |settings| match edit {
        true => crate::workflow::page::edit(settings, &scope_of(id), undo, platform()).map(|_| ()),
        false => undo_template(settings, undo),
    })
    .map(|_| ())
}

fn workflows(memory: &MemoryFile) -> Vec<Value> {
    LAYERS
        .iter()
        .map(|id| workflow_in(memory, &scope_of(id)))
        .collect()
}

#[test]
fn an_undo_asked_for_after_another_choice_is_turned_down() {
    let (mut sent, mut taken, mut played) = (Vec::new(), Vec::new(), 0);
    for (layer, chosen_in) in [
        (DEFAULT_PROFILE_ID, DEFAULT_PROFILE_ID),
        (PROFILE, PROFILE),
        (PROFILE, DEFAULT_PROFILE_ID),
    ] {
        for changed in CHANGES {
            for (then, since) in pairs() {
                let memory = with_second_end();
                choose(&memory, chosen_in, then);
                let undo = change(&memory, layer, changed);
                let shown = mode_in(&memory, layer);
                let chosen = choice_taken(&memory, chosen_in, since);
                if chosen.is_none() || mode_in(&memory, layer) == shown {
                    continue;
                }
                played += 1;
                let case = format!("{changed:?} in {layer}, {then} -> {since} in {chosen_in}");
                let before = workflows(&memory);
                let done = undone(&memory, layer, &undo);
                let against = sent_against_the_choice(&memory);
                if !against.is_empty() {
                    sent.push(format!("{case}: {against:?}"));
                }
                if done.is_ok() || mode_in(&memory, layer) != since || workflows(&memory) != before
                {
                    taken.push(format!("{case}: {done:?}"));
                }
            }
        }
    }
    assert!(played > 30, "only {played} cases");
    assert!(
        sent.is_empty(),
        "{} of {played} send against the choice:\n{}",
        sent.len(),
        sent.join("\n")
    );
    assert!(
        taken.is_empty(),
        "{} of {played} not turned down:\n{}",
        taken.len(),
        taken.join("\n")
    );
}

/// Whether the window has an undo for it: only where something was replaced.
fn replaced_something(undo: &Value) -> bool {
    undo.as_array().is_none_or(|each| !each.is_empty())
}

/// The button shows the same choice throughout: the profile's own first,
/// then the defaults'. What the undo brings back is the profile's own, which
/// was given to the defaults since: it is turned down.
#[test]
fn an_undo_after_the_profile_s_choice_became_the_defaults_is_turned_down() {
    let (mut sent, mut played) = (Vec::new(), 0);
    for (then, since) in pairs() {
        for (by_template, changed) in [true, false]
            .into_iter()
            .flat_map(|by| [(by, Changed::Key), (by, Changed::KeyThenHoldTime)])
        {
            let memory = with_second_end();
            choose(&memory, DEFAULT_PROFILE_ID, then);
            change(&memory, PROFILE, changed);
            let undo = match by_template {
                true => template(&memory, PROFILE),
                false => match choice_taken(&memory, PROFILE, since) {
                    Some(undo) => undo,
                    None => continue,
                },
            };
            // A template chooses "On Request".
            if mode_in(&memory, PROFILE) != since || !replaced_something(&undo) {
                continue;
            }
            as_default(&memory);
            assert_eq!(mode_in(&memory, PROFILE), since);
            played += 1;
            let before = workflows(&memory);
            let done = undone(&memory, PROFILE, &undo);
            let shown = mode_in(&memory, PROFILE);
            let against = sent_against_the_choice(&memory);
            let stays = workflows(&memory) == before;
            if !against.is_empty() || shown != since || done.is_ok() || !stays {
                let by = if by_template { "template" } else { "choice" };
                sent.push(format!(
                    "{changed:?}, {then} -> {since} by {by}, undo {done:?}, shows {shown}: {against:?}"
                ));
            }
        }
    }
    assert!(played > 3, "only {played} cases");
    assert!(
        sent.is_empty(),
        "{} of {played}:\n{}",
        sent.len(),
        sent.join("\n")
    );
}

#[test]
fn an_undo_goes_through_as_long_as_the_choice_is_the_same() {
    for layer in LAYERS {
        for (mode, changed) in MODES
            .into_iter()
            .flat_map(|mode| CHANGES.map(|changed| (mode, changed)))
        {
            let memory = with_second_end();
            choose(&memory, layer, mode);
            let first = edited(&memory, &scope_of(layer), renamed("f6", "f8")).undo;
            edited(&memory, &scope_of(layer), renamed("f8", "f6"));
            assert!(first.is_some());
            let before = workflow_in(&memory, &scope_of(layer));
            let undo = change(&memory, layer, changed);
            undone(&memory, layer, &undo)
                .unwrap_or_else(|code| panic!("{changed:?} in {layer}, {mode}: {code}"));
            assert_eq!(sent_against_the_choice(&memory), Vec::<String>::new());
            // What the undo notes stays with the window, out of every file.
            let kept = crate::settings::kept_workflows(&memory);
            let settings = crate::settings::load(&memory);
            for stored in [json!(settings), json!(kept)] {
                assert!(!stored.to_string().contains("\"left\""));
            }
            if matches!(changed, Changed::Key | Changed::Template) {
                assert_eq!(mode_in(&memory, layer), mode);
                assert!(
                    same(&workflow_in(&memory, &scope_of(layer)), &before),
                    "{changed:?} in {layer}, {mode}"
                );
            }
        }
    }
}

#[test]
fn the_choice_itself_is_taken_back_with_the_workflow_it_replaced_and_the_undo_before() {
    let mut played = 0;
    for layer in LAYERS {
        for (then, since) in pairs() {
            let memory = with_second_end();
            choose(&memory, layer, then);
            hold_ms(&memory, &scope_of(layer), 600);
            let first = workflow_in(&memory, &scope_of(layer));
            let key = change(&memory, layer, Changed::Key);
            let own = workflow_in(&memory, &scope_of(layer));
            let choice = choice_taken(&memory, layer, since);
            let Some(choice) = choice.filter(replaced_something) else {
                continue;
            };
            played += 1;
            let case = format!("{then} -> {since} in {layer}");
            undone(&memory, layer, &choice).unwrap_or_else(|code| panic!("{case}: {code}"));
            assert_eq!(mode_in(&memory, layer), then, "{case}");
            assert!(
                same(&workflow_in(&memory, &scope_of(layer)), &own),
                "{case}"
            );
            undone(&memory, layer, &key).unwrap_or_else(|code| panic!("{case}, key: {code}"));
            assert!(
                same(&workflow_in(&memory, &scope_of(layer)), &first),
                "{case}, key"
            );
            assert_eq!(sent_against_the_choice(&memory), Vec::<String>::new());
        }
    }
    assert!(played > 3, "only {played} cases");
}

#[test]
fn an_undo_that_does_not_say_its_choice_is_turned_down() {
    fn without_the_choice(undo: &mut Value) {
        match undo {
            Value::Array(each) => each.iter_mut().for_each(without_the_choice),
            one => {
                one.as_object_mut().unwrap().remove("left");
            }
        }
    }
    for layer in LAYERS {
        for changed in CHANGES {
            let memory = with_second_end();
            let mut undo = change(&memory, layer, changed);
            without_the_choice(&mut undo);
            let before = workflows(&memory);
            assert!(
                undone(&memory, layer, &undo).is_err(),
                "{changed:?} in {layer}"
            );
            assert_eq!(workflows(&memory), before, "{changed:?} in {layer}");
        }
    }
}

mod since;
