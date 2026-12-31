//! A change of the defaults and its undo, or the state before it brought
//! back: every profile holds as its own exactly what it held before, and
//! goes on following the defaults in everything else.

use std::collections::{BTreeMap, BTreeSet};

use super::sequences::Random;
use super::*;
use crate::settings::AppSettings;
use crate::workflow::templates::Template;

pub(super) const SWITCH: &str = "word_list_llm_check";
pub(super) const OTHER: &str = "profile_1795300000009";
pub(super) const THIRD: &str = "profile_1795300000019";

pub(super) fn scope_of(id: &str) -> Scope {
    match id {
        "default" => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

/// What a layer holds: whether its workflow is its own, one a person changed
/// or the defaults', that workflow, and everything else with what of it is
/// its own.
#[derive(Debug, Clone)]
pub(super) struct Held {
    pub(super) rest: Value,
    pub(super) lossless: Option<bool>,
    pub(super) workflow: Value,
}

impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        self.rest == other.rest
            && self.lossless == other.lossless
            && same(&self.workflow, &other.workflow)
    }
}

pub(super) type AllHeld = BTreeMap<String, Held>;

pub(super) fn held(memory: &MemoryFile) -> AllHeld {
    let settings = crate::settings::load(memory);
    let of = |id: &str, stored: Option<&Value>, mut rest: Value| {
        if let Some(values) = rest.pointer_mut("/values") {
            values.as_object_mut().unwrap().remove("workflow");
        }
        let values = values_of(&settings, &scope_of(id)).unwrap();
        let workflow = values.workflow.unwrap();
        let held = Held {
            rest,
            lossless: stored.map(|stored| stored["from_lists"]["lossless"] == json!(true)),
            workflow,
        };
        (id.to_string(), held)
    };
    let defaults = settings.default_values.as_ref().unwrap();
    let mut all = AllHeld::from([of(
        "default",
        defaults.workflow.as_ref(),
        json!({ "values": defaults }),
    )]);
    all.extend(settings.profiles.iter().map(|profile| {
        let rest = serde_json::to_value(profile).unwrap();
        of(&profile.id, profile.values.workflow.as_ref(), rest)
    }));
    all
}

/// What differs, shortly.
pub(super) fn difference(before: &AllHeld, now: &AllHeld) -> Vec<String> {
    let mut found = Vec::new();
    for (id, was) in before {
        let is = &now[id];
        if was == is {
            continue;
        }
        let (then, values) = (&was.rest["values"], &is.rest["values"]);
        let fields = then.as_object().unwrap().iter();
        let others: Vec<String> = fields
            .filter(|(field, value)| values[*field] != **value)
            .map(|(field, value)| format!("{field}: {value} -> {}", values[field]))
            .collect();
        found.push(format!(
            "{id}: {others:?}, own {} -> {}, entries {} -> {}, by the lists {:?} -> {:?}, check {} -> {}, same workflow {}",
            was.rest["own"],
            is.rest["own"],
            was.rest["own_entries"],
            is.rest["own_entries"],
            was.lossless,
            is.lossless,
            was.rest["values"][SWITCH],
            is.rest["values"][SWITCH],
            same(&was.workflow, &is.workflow),
        ));
    }
    found
}

fn unchanged(before: &AllHeld, memory: &MemoryFile, what: &str) {
    for memory in [memory, &restarted(memory)] {
        let found = difference(before, &held(memory));
        assert!(found.is_empty(), "{what}: {found:#?}");
    }
}

/// `held` without the names' check: neither the switch nor the ends' steps.
fn but_the_check(mut all: AllHeld) -> AllHeld {
    for held in all.values_mut() {
        held.rest["values"].as_object_mut().unwrap().remove(SWITCH);
        if let Some(own) = held.rest["own"].as_array_mut() {
            own.retain(|field| field != SWITCH);
        }
        for exit in held.workflow["exits"].as_array_mut().unwrap() {
            let steps = exit["steps"].as_array_mut().into_iter();
            steps.for_each(|steps| steps.retain(|step| step["do"] != json!("check_names")));
        }
    }
    all
}

/// Whether some end of `scope` checks the names.
fn an_end_checks(memory: &MemoryFile, scope: &Scope) -> bool {
    let exits = page_of(memory, scope).exits;
    let mut steps = exits.iter().filter_map(|exit| exit.steps.as_array());
    steps.any(|steps| steps.iter().any(|step| step["do"] == json!("check_names")))
}

/// The state before brought back in the defaults, where one is offered.
fn brought_back_if_offered(memory: &MemoryFile) {
    if offered(memory, &Scope::Defaults).is_some() {
        brought_back(memory, &Scope::Defaults).unwrap();
    }
}

fn check(memory: &MemoryFile, scope: &Scope) -> bool {
    let settings = crate::settings::load(memory);
    values_of(&settings, scope).unwrap().word_list_llm_check
}

pub(super) fn make(memory: &MemoryFile, planned: &PlannedChange) -> Result<(), String> {
    use crate::profile_layers as layers;
    crate::settings::update(memory, |settings| match planned.clone() {
        PlannedChange::SetValue {
            scope,
            field,
            value,
        } => layers::set_value(settings, &scope, &field, value),
        PlannedChange::SetEntry {
            scope,
            field,
            entry_id,
            entry,
        } => layers::set_entry(settings, &scope, &field, &entry_id, entry),
        PlannedChange::RemoveEntry {
            scope,
            field,
            entry_id,
        } => layers::remove_entry(settings, &scope, &field, &entry_id),
        PlannedChange::UseAsDefault { id, field } => {
            layers::adopt_as_default(settings, &id, &field)
        }
        _ => unreachable!(),
    })
    .map(|_| ())
}

/// Makes `planned` as the window does and gives back what it would undo it
/// with; `None` where it keeps nothing to undo it.
pub(super) fn made(memory: &MemoryFile, planned: PlannedChange) -> Result<Option<Value>, String> {
    let kept = crate::settings::kept_workflows(memory);
    let settings = crate::settings::load(memory);
    let asked = replaced_by(
        &settings,
        kept.as_ref(),
        std::slice::from_ref(&planned),
        platform(),
    );
    let mut own = None;
    match &planned {
        PlannedChange::EditWorkflow { scope, edit } => {
            crate::settings::update_made(memory, made_by(edit), |settings| {
                own = super::edit(settings, scope, edit, platform())?.undo;
                Ok(())
            })?;
        }
        PlannedChange::ApplyTemplate { scope, template } => {
            crate::settings::update_made(memory, MadeBy::Anew, |settings| {
                own = Some(apply_template(settings, scope, *template, platform())?);
                Ok(())
            })?;
        }
        PlannedChange::RestorePrevious { scope, .. } => own = Some(brought_back(memory, scope)?),
        planned => make(memory, planned)?,
    }
    // `bringsBack` of the window.
    let brings_back = [&asked.layers, &asked.carried, &asked.holds];
    let whole = brings_back.iter().any(|layers| !layers.is_empty()) || !asked.follows.is_empty();
    Ok(if whole { Some(asked.undo) } else { own })
}

/// The page's undo by what [`made`] gave.
pub(super) fn undone(memory: &MemoryFile, scope: &Scope, undo: &Value) -> Result<(), String> {
    crate::settings::update_made(memory, MadeBy::TakenBack, |settings| {
        if undo.get("op").is_some() {
            super::edit(settings, scope, undo, platform()).map(|_| ())
        } else {
            undo_template(settings, undo)
        }
    })
    .map(|_| ())
}

fn template() -> PlannedChange {
    PlannedChange::ApplyTemplate {
        scope: Scope::Defaults,
        template: Template::SeparateKeys,
    }
}

fn set(scope: Scope, field: &str, value: Value) -> PlannedChange {
    PlannedChange::SetValue {
        scope,
        field: field.to_string(),
        value,
    }
}

fn without_second_end() -> PlannedChange {
    PlannedChange::RemoveEntry {
        scope: Scope::Defaults,
        field: "end_keys".to_string(),
        entry_id: SECOND_END.to_string(),
    }
}

/// The exit of the defaults' second end, on F6.
fn second_exit(memory: &MemoryFile, scope: &Scope) -> EditableExit {
    let exits = page_of(memory, scope).exits;
    exits
        .iter()
        .filter(|exit| exit.on == "press" && exit.keys.as_deref() == Some("f6"))
        .find(|exit| rests(&exits, exit.to))
        .unwrap()
        .clone()
}

/// Takes the check of the names from one end of `scope`, whose switch stays
/// on.
pub(super) fn one_end_unchecked(memory: &MemoryFile, scope: &Scope) {
    let end = second_exit(memory, scope);
    let mut steps = end.steps.as_array().unwrap().clone();
    steps.retain(|step| step["do"] != json!("check_names"));
    assert_ne!(steps.len(), end.steps.as_array().unwrap().len());
    let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
    edited(memory, scope, edit);
}

/// Defaults that check the names but at one end, and a profile with an end
/// of its own that follows their switch.
fn beside_one_end_unchecked() -> MemoryFile {
    let memory = with_second_end();
    make(&memory, &set(Scope::Defaults, SWITCH, json!(true))).unwrap();
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    one_end_unchecked(&memory, &Scope::Defaults);
    assert!(check(&memory, &Scope::Defaults) && check(&memory, &profile_scope()));
    assert!(!says_it_follows(&memory));
    memory
}

/// A profile whose only own thing is the defaults' second end switched off.
fn second_end_off() -> MemoryFile {
    let memory = with_second_end();
    let off = PlannedChange::RemoveEntry {
        scope: profile_scope(),
        field: "end_keys".to_string(),
        entry_id: SECOND_END.to_string(),
    };
    make(&memory, &off).unwrap();
    assert_eq!(held(&memory)[PROFILE].lossless, Some(true));
    memory
}

/// The defaults' switch set otherwise reaches the profile.
fn follows_the_switch(memory: &MemoryFile) {
    for value in [false, true] {
        make(memory, &set(Scope::Defaults, SWITCH, json!(value))).unwrap();
        assert_eq!(check(memory, &profile_scope()), value);
    }
}

#[test]
fn the_names_check_of_a_profile_follows_the_defaults_again_after_an_undo() {
    let changes = [
        template(),
        set(Scope::Defaults, "post_process_mode", json!("always")),
    ];
    for change in changes {
        // The choice goes into the drawing, and no switch with it.
        let anew = matches!(change, PlannedChange::ApplyTemplate { .. });
        let memory = beside_one_end_unchecked();
        let before = held(&memory);
        let what = format!("{change:?}");
        let undo = made(&memory, change).unwrap();
        let undo = undo.unwrap_or_else(|| panic!("no undo of {what}"));
        // The defaults' switch goes off where their workflow is made anew,
        // and the profile keeps its own.
        assert_eq!(check(&memory, &Scope::Defaults), !anew, "{what}");
        assert!(check(&memory, &profile_scope()), "{what}");
        undone(&memory, &Scope::Defaults, &undo).unwrap();
        unchanged(&before, &memory, &what);
        follows_the_switch(&memory);
    }
}

#[test]
fn a_workflow_nobody_changed_is_the_lists_again_after_an_undo() {
    // On the page, where nothing is asked about, and in the lists beside a
    // changed workflow, whose replacement is.
    let memory = second_end_off();
    let page = page_of(&memory, &Scope::Defaults);
    let on_f6 = page
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some("f6"));
    let edits: Vec<Value> = on_f6
        .map(|exit| json!({ "op": "remove_exit", "exit": exit.id }))
        .collect();
    let edit = json!({ "op": "several", "edits": edits });
    let on_the_page = PlannedChange::EditWorkflow {
        scope: Scope::Defaults,
        edit,
    };
    let beside = second_end_off();
    hold_ms(&beside, &Scope::Defaults, 600);
    let by_template = second_end_off();
    for (memory, change) in [
        (memory, on_the_page),
        (beside, without_second_end()),
        (by_template, template()),
    ] {
        let before = held(&memory);
        let what = format!("{change:?}");
        let undo = made(&memory, change).unwrap().expect("an undo");
        assert_eq!(held(&memory)[PROFILE].lossless, Some(false), "{what}");
        undone(&memory, &Scope::Defaults, &undo).unwrap();
        unchanged(&before, &memory, &what);
        // Nobody is asked about a workflow nobody changed.
        let kept = crate::settings::kept_workflows(&memory);
        let own_end = set(profile_scope(), "post_process_mode", json!("never"));
        let settings = crate::settings::load(&memory);
        let asked = replaced_by(&settings, kept.as_ref(), &[own_end], platform());
        assert!(asked.is_empty(), "{what}: {asked:#?}");
    }
}

/// Defaults with a hold time of their own, a profile that follows them with
/// a switch of its own that says what theirs does, and what undoes that
/// another profile's switch took the place of theirs, which gave the first
/// a copy of their workflow.
fn a_copy_by_another_profile_s_switch() -> (MemoryFile, AllHeld, Value) {
    let memory = with_second_end();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        let other = crate::profiles::Profile::new(OTHER, "Other", values);
        settings.profiles.push(other);
        Ok(())
    })
    .unwrap();
    make(&memory, &set(Scope::Defaults, SWITCH, json!(false))).unwrap();
    make(&memory, &set(profile_scope(), SWITCH, json!(true))).unwrap();
    make(&memory, &set(scope_of(OTHER), SWITCH, json!(true))).unwrap();
    crate::settings::update(&memory, |settings| {
        let profile = &mut settings.profiles[0];
        profile.values.word_list_llm_check = false;
        Ok(())
    })
    .unwrap();
    hold_ms(&memory, &Scope::Defaults, 600);
    assert!(says_it_follows(&memory));
    let before = held(&memory);
    let change = PlannedChange::UseAsDefault {
        id: OTHER.to_string(),
        field: SWITCH.to_string(),
    };
    let undo = made(&memory, change).unwrap().expect("an undo");
    assert_eq!(held(&memory)[PROFILE].lossless, Some(false));
    (memory, before, undo)
}

#[test]
fn a_profile_that_followed_the_defaults_follows_them_again_after_an_undo() {
    let (memory, before, undo) = a_copy_by_another_profile_s_switch();
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    unchanged(&before, &memory, "a switch made the default");
}

#[test]
fn a_hold_time_set_in_such_a_profile_since_stays_though_the_lists_say_it_too() {
    let (memory, _, undo) = a_copy_by_another_profile_s_switch();
    let lists = crate::settings::load(&memory).hold_threshold_ms as u32;
    assert_ne!(lists, 600);
    hold_ms(&memory, &profile_scope(), lists);
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    assert_eq!(defaults_hold(&memory), 600);
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, lists);
    assert!(!says_it_follows(&memory));
}

#[test]
fn a_switch_of_its_own_that_says_the_defaults_leaves_a_profile_following_them() {
    // Its switch was theirs' too; theirs set otherwise by a template, which
    // is taken back, or by a person, which no state brought back takes away.
    for by_template in [true, false] {
        let is = by_template;
        let memory = with_second_end();
        make(&memory, &set(Scope::Defaults, SWITCH, json!(is))).unwrap();
        crate::settings::update(&memory, |settings| {
            settings.profiles[0].own.insert(SWITCH.to_string());
            Ok(())
        })
        .unwrap();
        if by_template {
            one_end_unchecked(&memory, &Scope::Defaults);
        }
        assert_eq!(held(&memory)[PROFILE].rest["own"], json!([SWITCH]));
        assert!(says_it_follows(&memory), "check {is}");
        let before = held(&memory);
        if by_template {
            let undo = made(&memory, template()).unwrap().unwrap();
            assert!(!check(&memory, &Scope::Defaults));
            undone(&memory, &Scope::Defaults, &undo).unwrap();
            unchanged(&before, &memory, "a template");
            continue;
        }
        make(&memory, &set(Scope::Defaults, SWITCH, json!(!is))).unwrap();
        assert!(!says_it_follows(&memory), "check {is}");
        let memory = restarted(&memory);
        brought_back_if_offered(&memory);
        assert_eq!(check(&memory, &Scope::Defaults), !is);
        assert_eq!(check(&memory, &profile_scope()), is);
        assert!(!says_it_follows(&memory), "check {is}");
    }
}

#[test]
fn what_the_person_set_in_the_profile_since_stays_after_an_undo() {
    // The switch: set otherwise in the profile after the change.
    let memory = beside_one_end_unchecked();
    let undo = made(&memory, template()).unwrap().unwrap();
    make(&memory, &set(profile_scope(), SWITCH, json!(false))).unwrap();
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    assert!(check(&memory, &Scope::Defaults) && !check(&memory, &profile_scope()));
    assert_eq!(
        held(&memory)[PROFILE].rest["own"],
        json!([SWITCH, "workflow"])
    );
    // Something else changed there doesn't make the switch its own.
    let memory = beside_one_end_unchecked();
    let undo = made(&memory, template()).unwrap().unwrap();
    end_in_the_list(&memory, &profile_scope(), "end_1795307930037", "f9");
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    assert_eq!(held(&memory)[PROFILE].rest["own"], json!(["workflow"]));
    follows_the_switch(&memory);
    // The workflow: changed on its page after the change.
    let memory = second_end_off();
    hold_ms(&memory, &Scope::Defaults, 600);
    let undo = made(&memory, without_second_end()).unwrap().unwrap();
    hold_ms(&memory, &profile_scope(), 900);
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 900);
    assert_eq!(held(&memory)[PROFILE].lossless, Some(false));
}

#[test]
fn the_state_before_brought_back_leaves_the_profiles_what_they_held() {
    for change in [template(), without_second_end()] {
        for start in [beside_one_end_unchecked, second_end_off] {
            let memory = start();
            let before = held(&memory);
            let what = format!("{change:?}");
            // An end drawn otherwise goes only in the drawing.
            if let Err(code) = made(&memory, change.clone()) {
                assert!(code.starts_with(crate::workflow::stored::STAYS), "{code}");
                continue;
            }
            let after = held(&memory);
            assert_ne!(after, before, "{what}");
            // After a restart too, and there and back again: all but the
            // names' check, which the template switched off and which asks
            // a language model.
            let memory = restarted(&memory);
            let undo = brought_back(&memory, &Scope::Defaults).unwrap();
            let now = held(&memory);
            let found = difference(&but_the_check(before), &but_the_check(now));
            assert!(found.is_empty(), "{what}: {found:#?}");
            for (id, held) in &after {
                let is = check(&memory, &scope_of(id));
                assert_eq!(held.rest["values"][SWITCH], json!(is), "{what}: {id}");
                assert_eq!(an_end_checks(&memory, &scope_of(id)), is, "{what}: {id}");
            }
            let there = copy_of(&memory);
            brought_back(&there, &Scope::Defaults).unwrap();
            unchanged(&after, &there, &format!("{what}, brought back twice"));
            taken_back(&memory, &undo);
            unchanged(&after, &memory, &format!("{what}, taken back"));
        }
    }
}

#[test]
fn a_profile_that_follows_the_defaults_by_now_gets_nothing_of_its_own_back() {
    let memory = second_end_off();
    made(&memory, without_second_end()).unwrap();
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_profile(settings, PROFILE)
    })
    .unwrap();
    assert!(says_it_follows(&memory));
    brought_back(&memory, &Scope::Defaults).unwrap();
    assert!(says_it_follows(&memory));
    assert!(held(&memory)[PROFILE].rest["own_entries"]
        .as_object()
        .unwrap()
        .is_empty());
}

#[test]
fn a_profile_reset_to_the_defaults_meanwhile_goes_on_following_them() {
    let switched = || set(Scope::Defaults, SWITCH, json!(false));
    let mut found = Vec::new();
    for start in [beside_one_end_unchecked, second_end_off] {
        for change in [template(), without_second_end(), switched()] {
            for previous in [false, true] {
                let memory = start();
                let undo = match made(&memory, change.clone()) {
                    Ok(undo) => undo,
                    // An end drawn otherwise goes only in the drawing.
                    Err(code) if code.starts_with(crate::workflow::stored::STAYS) => continue,
                    Err(code) => panic!("{change:?}: {code}"),
                };
                assert!(!says_it_follows(&memory), "{change:?}");
                crate::settings::update(&memory, |settings| {
                    crate::profile_layers::reset_profile(settings, PROFILE)
                })
                .unwrap();
                match undo {
                    _ if previous => {
                        brought_back(&memory, &Scope::Defaults).unwrap();
                    }
                    Some(undo) => undone(&memory, &Scope::Defaults, &undo).unwrap(),
                    None => continue,
                }
                let is = &held(&memory)[PROFILE];
                let nothing = is.rest["own"] == json!([]) && is.rest["own_entries"] == json!({});
                if !(nothing && says_it_follows(&memory)) {
                    found.push(format!(
                        "{change:?}, previous {previous}: {}, {}",
                        is.rest["own"], is.rest["own_entries"]
                    ));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_workflow_changed_in_a_profile_since_is_there_or_can_be_brought_back() {
    let mut found = Vec::new();
    for start in [beside_one_end_unchecked, second_end_off] {
        for change in [template(), without_second_end()] {
            let memory = start();
            // A change the window doesn't ask about has no undo, and one the
            // drawing can't take isn't made.
            let Some(undo) = made(&memory, change.clone()).ok().flatten() else {
                continue;
            };
            hold_ms(&memory, &profile_scope(), 900);
            let hold = |memory: &MemoryFile| page_of(memory, &profile_scope()).hold_ms;
            undone(&memory, &Scope::Defaults, &undo).unwrap();
            if hold(&memory) == 900 {
                continue;
            }
            let memory = restarted(&memory);
            let back = brought_back(&memory, &profile_scope());
            if hold(&memory) != 900 {
                found.push(format!("{change:?}: {back:?}, {}", hold(&memory)));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn what_the_change_noted_goes_back_and_what_a_person_made_of_it_stays() {
    // The template leaves the profile a workflow noted as a person's.
    for made_since in [false, true] {
        let memory = second_end_off();
        let (before, defaults) = (held(&memory), workflow_in(&memory, &Scope::Defaults));
        let undo = made(&memory, template()).unwrap().unwrap();
        assert_eq!(held(&memory)[PROFILE].lossless, Some(false));
        if made_since {
            hold_ms(&memory, &profile_scope(), 900);
            let drawn = workflow_in(&memory, &profile_scope());
            undone(&memory, &Scope::Defaults, &undo).unwrap();
            assert!(same(&workflow_in(&memory, &Scope::Defaults), &defaults));
            assert!(same(&workflow_in(&memory, &profile_scope()), &drawn));
        } else {
            undone(&memory, &Scope::Defaults, &undo).unwrap();
            unchanged(&before, &memory, "nothing since");
        }
    }
}

/// The page's own changes of the defaults, whose undo gives their lists back.
#[test]
fn an_undo_of_a_change_on_the_page_takes_no_workflow_a_profile_got_since() {
    let mut lost = Vec::new();
    for nr in 0..4 {
        for since in 0..3 {
            let memory = with_second_end();
            let exit = second_exit(&memory, &Scope::Defaults);
            let edit = match nr {
                0 => json!({ "op": "remove_exit", "exit": exit.id }),
                1 => json!({ "op": "rename_key", "from": "f6", "to": "f10" }),
                2 => key_of(&exit, "f10"),
                _ => json!({ "op": "set_hold_ms", "ms": 600 }),
            };
            let undo = edited(&memory, &Scope::Defaults, edit.clone())
                .undo
                .unwrap();
            let scope = profile_scope();
            match since {
                0 => drop(hold_ms(&memory, &scope, 900)),
                1 => {
                    let end = end_in(&memory, &scope);
                    drop(edited(&memory, &scope, key_of(&end, "f9")));
                }
                _ => {
                    let end = end_in(&memory, &scope);
                    let steps = steps_with_key(&end.steps, true);
                    let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
                    drop(edited(&memory, &scope, edit));
                }
            }
            let before = held(&memory);
            let done = undone(&memory, &Scope::Defaults, &undo);
            let now = held(&memory);
            let (was, is) = (&before[PROFILE], &now[PROFILE]);
            // A shortcut's name in the lists is its name in every workflow.
            let named = match nr {
                1 => was.workflow.to_string().replace("\"f10\"", "\"f6\""),
                _ => was.workflow.to_string(),
            };
            let named = serde_json::from_str(&named).unwrap();
            let stays = is.lossless == Some(false) && same(&named, &is.workflow);
            let nothing = done.is_ok() || difference(&before, &now).is_empty();
            if !stays || !nothing {
                lost.push(format!("{edit}, since {since}: {done:?}"));
            }
        }
    }
    assert!(
        lost.is_empty(),
        "{} of 12:\n{}",
        lost.len(),
        lost.join("\n")
    );
}

#[test]
fn an_end_the_person_took_the_check_from_never_gets_it_back_by_the_defaults_state() {
    // Nothing goes to a language model at that end, also once the profile's
    // lists have made its workflow anew.
    for unchecked in [true, false] {
        let memory = with_second_end();
        make(&memory, &set(Scope::Defaults, SWITCH, json!(true))).unwrap();
        end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
        if unchecked {
            one_end_unchecked(&memory, &profile_scope());
        } else {
            hold_ms(&memory, &profile_scope(), 700);
        }
        make(&memory, &set(Scope::Defaults, SWITCH, json!(false))).unwrap();
        // The drawing given up, its own lists make its workflow.
        crate::settings::update(&memory, |settings| {
            crate::profile_layers::reset_values(settings, PROFILE, &["workflow".to_string()])
        })
        .unwrap();
        assert_eq!(held(&memory)[PROFILE].lossless, Some(true));
        let memory = restarted(&memory);
        let own = held(&memory)[PROFILE].rest["own"].clone();
        brought_back_if_offered(&memory);
        // The defaults' switch stays off, as the person set it.
        for scope in [Scope::Defaults, profile_scope()] {
            assert!(!check(&memory, &scope) && !an_end_checks(&memory, &scope));
        }
        assert_eq!(held(&memory)[PROFILE].rest["own"], own);
    }
}

#[test]
fn an_undo_of_an_earlier_version_still_brings_the_defaults_back() {
    let memory = beside_one_end_unchecked();
    let before = held(&memory);
    let mut undo = made(&memory, template()).unwrap().unwrap();
    for undo in undo.as_array_mut().into_iter().flatten() {
        undo.as_object_mut().unwrap().remove("noted");
    }
    undone(&memory, &Scope::Defaults, &undo).unwrap();
    assert!(held(&memory)["default"] == before["default"]);
}

/// A change a person may make in layer `id`, by the page or the lists.
pub(super) fn any_change(
    random: &mut Random,
    settings: &AppSettings,
    id: &str,
    nr: usize,
) -> PlannedChange {
    let scope = scope_of(id);
    let page = editing(settings, &scope, platform()).unwrap();
    let ends: Vec<&EditableExit> = page
        .exits
        .iter()
        .filter(|exit| exit.on == "press" && exit.from != 0 && rests(&page.exits, exit.to))
        .filter(|exit| exit.steps[0]["do"] == json!("stop_recording"))
        .collect();
    let field = "end_keys".to_string();
    let entries = values_of(settings, &scope).unwrap().end_keys;
    let entry = entries[random.below(entries.len())].clone();
    let edit = |edit: Value| PlannedChange::EditWorkflow {
        scope: scope.clone(),
        edit,
    };
    let exit = (!ends.is_empty()).then(|| ends[random.below(ends.len())]);
    match (random.below(13), exit) {
        (0, _) => edit(json!({ "op": "set_hold_ms", "ms": random.of(&[300, 400, 600]) })),
        (1 | 2, Some(exit)) => {
            let mut steps = exit.steps.as_array().unwrap().clone();
            let had = steps.len();
            steps.retain(|step| step["do"] != json!("check_names"));
            if steps.len() == had {
                let steps = steps_with_key(&exit.steps, true);
                edit(json!({ "op": "set_steps_of_end", "exit": exit.id, "steps": steps }))
            } else {
                edit(json!({ "op": "set_steps_of_end", "exit": exit.id, "steps": steps }))
            }
        }
        (3 | 4, Some(exit)) => edit(json!({ "op": "remove_exit", "exit": exit.id })),
        (5, Some(exit)) => {
            edit(json!({ "op": "rename_key", "from": exit.keys, "to": random.of(&["f9", "f10"]) }))
        }
        (6, _) => PlannedChange::ApplyTemplate {
            scope,
            template: random.of(&Template::ALL),
        },
        (7, _) => {
            let mut entry = entry;
            entry.id = format!("end_18{nr:011}");
            entry.shortcut = random.of(&["f7", "f8", "f11"]).to_string();
            PlannedChange::SetEntry {
                scope,
                field,
                entry_id: entry.id.clone(),
                entry: serde_json::to_value(entry).unwrap(),
            }
        }
        (8 | 9, _) => PlannedChange::RemoveEntry {
            scope,
            field,
            entry_id: entry.id,
        },
        (10, _) => set(
            scope,
            "post_process_mode",
            json!(random.of(&["never", "with_instruction_key"])),
        ),
        (11, _) if id != "default" => PlannedChange::UseAsDefault {
            id: id.to_string(),
            field: SWITCH.to_string(),
        },
        _ => {
            let check = values_of(settings, &scope).unwrap().word_list_llm_check;
            set(scope, SWITCH, json!(!check))
        }
    }
}

#[derive(Default)]
struct Counts {
    undone: usize,
    brought_back: usize,
    by_a_profile: usize,
}

/// The defaults with two ends, one of which doesn't check the names, and
/// three profiles.
pub(super) fn three_profiles() -> MemoryFile {
    let memory = three_profiles_by_the_lists();
    one_end_unchecked(&memory, &Scope::Defaults);
    memory
}

/// [`three_profiles`] before anybody changed a workflow.
pub(super) fn three_profiles_by_the_lists() -> MemoryFile {
    let memory = with_second_end();
    crate::settings::update(&memory, |settings| {
        for id in [OTHER, THIRD] {
            let values = settings.default_values.clone().unwrap();
            let profile = crate::profiles::Profile::new(id, id, values);
            settings.profiles.push(profile);
        }
        Ok(())
    })
    .unwrap();
    make(&memory, &set(Scope::Defaults, SWITCH, json!(true))).unwrap();
    // One profile with an end of its own, and one that has the defaults'
    // second end switched off and nothing else of its own.
    end_in_the_list(&memory, &scope_of(OTHER), "end_1795307930036", "f7");
    let off = PlannedChange::RemoveEntry {
        scope: scope_of(THIRD),
        field: "end_keys".to_string(),
        entry_id: SECOND_END.to_string(),
    };
    make(&memory, &off).unwrap();
    memory
}

/// One sequence: up to three changes, each undone the way the window does,
/// the last first, then one that stays.
fn sequence(seed: u64, steps: usize, counts: &mut Counts, found: &mut Vec<String>) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let memory = three_profiles();
    let mut log = Vec::new();
    for nr in 0..steps {
        let mut stack = Vec::new();
        let mut touched = BTreeSet::new();
        for _ in 0..=random.below(3) {
            // Mostly the defaults': only what reaches others is of interest.
            let id = random.of(&["default", "default", PROFILE, OTHER]);
            let settings = crate::settings::load(&memory);
            let change = any_change(&mut random, &settings, id, nr);
            let what = format!("{change:?}");
            let before = held(&memory);
            let trial = copy_of(&memory);
            // One without an undo ends what can be undone after it.
            let Ok(Some(undo)) = made(&trial, change.clone()) else {
                continue;
            };
            made(&memory, change).unwrap();
            stack.push((id, what, before, undo));
            if id != "default" || random.below(2) == 0 {
                continue;
            }
            // The state before it, brought back on trial.
            let (_, what, before, _) = stack.last().unwrap();
            if offered(&trial, &Scope::Defaults).is_some_and(|state| state.blocked.is_none()) {
                brought_back(&trial, &Scope::Defaults).unwrap();
                let now = held(&trial);
                if now["default"] == before["default"] {
                    counts.brought_back += 1;
                    // A profile's own changed workflow the change replaced
                    // is that profile's to bring back.
                    let mut before = before.clone();
                    before.retain(|_, was| was.lossless != Some(false));
                    for one in difference(&before, &now) {
                        found.push(format!("previous of {what}: {one}\n{log:#?}"));
                    }
                }
            }
        }
        while let Some((id, what, before, undo)) = stack.pop() {
            undone(&memory, &scope_of(id), &undo).unwrap_or_else(|code| panic!("{what}: {code}"));
            counts.undone += 1;
            counts.by_a_profile += usize::from(id != "default");
            let now = held(&memory);
            let mut before = before;
            if id != "default" {
                touched.insert(id);
            }
            // The page's undo of a change in a profile may leave what its
            // lists make noted as changed there.
            for (id, was) in &mut before {
                let is = &now[id];
                if touched.contains(id.as_str()) && same(&was.workflow, &is.workflow) {
                    was.lossless = is.lossless;
                }
            }
            for one in difference(&before, &now) {
                found.push(format!("undo of {what}: {one}\n{log:#?}"));
            }
        }
        let id = random.of(&["default", PROFILE, OTHER, THIRD]);
        let settings = crate::settings::load(&memory);
        let change = any_change(&mut random, &settings, id, 1000 + nr);
        log.push(format!("{change:?}"));
        if made(&memory, change).is_err() {
            log.pop();
        }
    }
}

/// Runs the sequences of `seeds`, four beside each other.
fn sequences(seeds: std::ops::Range<u64>, steps: usize) -> Counts {
    let mut counts = Counts::default();
    let mut found = Vec::new();
    std::thread::scope(|scope| {
        let part = |first: u64| {
            let seeds = seeds.clone().skip(first as usize).step_by(4);
            scope.spawn(move || {
                let (mut counts, mut found) = (Counts::default(), Vec::new());
                seeds.for_each(|seed| sequence(seed, steps, &mut counts, &mut found));
                (counts, found)
            })
        };
        let parts = [0, 1, 2, 3].map(part);
        for part in parts {
            let (more, what) = part.join().unwrap();
            counts.undone += more.undone;
            counts.brought_back += more.brought_back;
            counts.by_a_profile += more.by_a_profile;
            found.extend(what);
        }
    });
    found.sort_by_key(String::len);
    let shown = &found[..found.len().min(6)];
    assert!(found.is_empty(), "{} found: {shown:#?}", found.len());
    counts
}

#[test]
fn whatever_is_undone_leaves_every_profile_what_it_held() {
    let counts = sequences(1..5, 8);
    assert!(counts.undone >= 30, "only {} undone", counts.undone);
    assert!(counts.by_a_profile >= 5, "only {}", counts.by_a_profile);
    assert!(counts.brought_back >= 2, "only {}", counts.brought_back);
}

/// A box that ends a recording is taken away in one profile and brought back:
/// the profile's keys are what they were, each box by itself.
#[test]
fn a_box_taken_away_in_a_profile_and_brought_back_leaves_its_keys() {
    let start = three_profiles();
    let settings = crate::settings::load(&start);
    let (mut tried, mut found) = (0, Vec::new());
    for id in [OTHER, PROFILE, "default"] {
        let page = editing(&settings, &scope_of(id), platform()).unwrap();
        for exit in page
            .exits
            .iter()
            .filter(|exit| exit.on == "press" && exit.from != 0)
        {
            let memory = copy_of(&start);
            let before = held(&memory);
            let change = PlannedChange::EditWorkflow {
                scope: scope_of(id),
                edit: json!({ "op": "remove_exit", "exit": exit.id }),
            };
            let Ok(Some(undo)) = made(&memory, change) else {
                continue;
            };
            undone(&memory, &scope_of(id), &undo).unwrap();
            tried += 1;
            let mut before = before;
            before.get_mut(id).unwrap().lossless = held(&memory)[id].lossless;
            for one in difference(&before, &held(&memory)) {
                found.push(format!("{id}, {:?} from {}: {one}", exit.keys, exit.from));
            }
        }
    }
    assert!(tried > 5, "only {tried}");
    assert!(found.is_empty(), "{} of {tried}: {found:#?}", found.len());
}

/// The same for longer, by hand: `cargo test … -- --ignored`.
#[test]
#[ignore = "takes minutes"]
fn whatever_is_undone_leaves_every_profile_what_it_held_for_long() {
    let counts = sequences(100..148, 20);
    println!("{} undone", counts.undone);
}

/// A change made in the profile of `memory` and undone leaves it as it was,
/// its lists too, though they could say its workflow with another shortcut or
/// without one.
fn undone_in_the_profile(memory: &MemoryFile) {
    let before = held(memory);
    assert_eq!(before[PROFILE].lossless, Some(false));
    let end = end_in(memory, &profile_scope()).id;
    for edit in [
        json!({ "op": "set_hold_ms", "ms": 700 }),
        json!({ "op": "remove_exit", "exit": end }),
    ] {
        let done = edited(memory, &profile_scope(), edit.clone());
        edited(memory, &profile_scope(), done.undo.unwrap());
        unchanged(&before, memory, &edit.to_string());
    }
}

/// A profile with a workflow a person drew that says what its lists do, and
/// `template` in the defaults since.
fn drawn_beside(template: Template) -> MemoryFile {
    let memory = with_profile();
    let lists = defaults_hold(&memory);
    hold_ms(&memory, &profile_scope(), 900);
    hold_ms(&memory, &profile_scope(), lists);
    let scope = Scope::Defaults;
    made(&memory, PlannedChange::ApplyTemplate { scope, template }).unwrap();
    memory
}

#[test]
fn an_undo_in_a_profile_leaves_its_instruction_shortcut_on_after_a_template_of_the_defaults() {
    // The template's choice when a dictation is post-processed gives the
    // shortcut something to do, which the profile's drawing doesn't have.
    for template in Template::ALL {
        let memory = drawn_beside(template);
        let listed = &held(&memory)[PROFILE].rest["values"]["instruction_keys"];
        assert_eq!(listed.as_array().map(Vec::len), Some(1));
        undone_in_the_profile(&memory);
    }
}

#[test]
fn a_drawn_workflow_stays_the_person_s_after_an_undo_though_the_lists_say_it() {
    // One of the lists would go by the new hold time.
    for template in Template::ALL {
        let memory = drawn_beside(template);
        let was = page_of(&memory, &profile_scope()).hold_ms;
        let done = hold_ms(&memory, &profile_scope(), 700);
        edited(&memory, &profile_scope(), done.undo.unwrap());
        crate::settings::update(&memory, |settings| {
            settings.hold_threshold_ms = 650;
            Ok(())
        })
        .unwrap();
        let is = page_of(&memory, &profile_scope()).hold_ms;
        assert_eq!(is, was, "{template:?}");
    }
}

#[test]
fn an_undo_in_a_profile_leaves_a_shortcut_of_its_lists_the_keys_it_has_there() {
    // The hold time the lists go by becomes the drawing's.
    let memory = with_second_end();
    hold_ms(&memory, &profile_scope(), 900);
    edited(&memory, &profile_scope(), renamed("f6", "f9"));
    crate::settings::update(&memory, |settings| {
        settings.hold_threshold_ms = 900;
        Ok(())
    })
    .unwrap();
    undone_in_the_profile(&memory);
}

#[test]
fn an_undo_goes_in_though_the_lists_can_t_have_the_old_key_back() {
    // The drawing of a profile has the new key by now, its cancel the old one.
    let memory = with_second_end();
    hold_ms(&memory, &profile_scope(), 900);
    let done = edited(&memory, &Scope::Defaults, renamed("f6", "f10"));
    crate::settings::update(&memory, |settings| {
        let mut cancel = crate::profiles::default_values(settings).bindings["cancel"].clone();
        cancel.current_binding = "f6".to_string();
        let cancel = serde_json::to_value(cancel).unwrap();
        crate::profile_layers::set_entry(settings, &profile_scope(), "bindings", "cancel", cancel)
    })
    .unwrap();
    let before = held(&memory);
    edited(&memory, &Scope::Defaults, done.undo.unwrap());
    assert!(has_key(&memory, &Scope::Defaults, "f6") && !has_key(&memory, &Scope::Defaults, "f10"));
    assert_eq!(held(&memory)[PROFILE], before[PROFILE]);
}
