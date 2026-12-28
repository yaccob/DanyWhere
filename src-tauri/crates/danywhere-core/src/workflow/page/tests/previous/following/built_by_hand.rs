//! What a person built by hand in a profile stays what "Previous State"
//! brings back, however often DanyWhere made the profile's workflow anew
//! because the defaults changed.

use super::*;
use crate::workflow::templates::Template;

mod backup;
mod in_one_layer;
mod one_thing_changed;
mod two_windows;

const OTHER: &str = "profile_1795300000009";

fn other_scope() -> Scope {
    Scope::Profile {
        id: OTHER.to_string(),
    }
}

fn template(memory: &MemoryFile, scope: &Scope, template: Template) -> Value {
    let mut undo = None;
    crate::settings::update_made(memory, MadeBy::Anew, |settings| {
        undo = Some(apply_template(settings, scope, template, platform())?);
        Ok(())
    })
    .unwrap();
    undo.unwrap()
}

/// Builds in `scope` what no list can say: its hold time and a key typed at
/// the end; at each where the factory has several, as on macOS, since a new
/// one of the lists goes only where the others do the same.
fn built(memory: &MemoryFile, scope: &Scope, ms: u32) -> Value {
    hold_ms(memory, scope, ms);
    let mut drawn = Vec::new();
    for end in page_of(memory, scope).exits {
        if end.on != "press" || end.end.is_none() || drawn.contains(&end.end) {
            continue;
        }
        let steps = steps_with_key(&end.steps, true);
        let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
        edited(memory, scope, edit);
        drawn.push(end.end);
    }
    workflow_in(memory, scope)
}

/// What the person has in `scope`: its workflow and the end's name.
fn has(memory: &MemoryFile, scope: &Scope) -> (Value, String) {
    (workflow_in(memory, scope), name_of(memory, scope))
}

fn end_gone(memory: &MemoryFile, scope: &Scope, id: &str) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::remove_entry(settings, scope, "end_keys", id)
    })
    .unwrap();
}

fn mode_of_the_defaults(memory: &MemoryFile, mode: PostProcessMode) {
    crate::settings::update(memory, |settings| {
        let mode = serde_json::to_value(mode).unwrap();
        crate::profile_layers::set_value(settings, &Scope::Defaults, "post_process_mode", mode)
    })
    .unwrap();
}

/// What one press of "Previous State" leaves `scope` with.
fn one_press(memory: &MemoryFile, scope: &Scope) -> Value {
    brought_back(memory, scope).unwrap();
    workflow_in(memory, scope)
}

/// A profile whose own workflow a template replaced, into which the defaults'
/// new end then went; and the own one.
fn replaced_and_changed_elsewhere() -> (MemoryFile, Value) {
    let memory = with_profile();
    let own = built(&memory, &profile_scope(), 700);
    template(&memory, &profile_scope(), Template::SeparateKeys);
    let chosen = workflow_in(&memory, &profile_scope());
    end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
    assert!(!same(&workflow_in(&memory, &profile_scope()), &chosen));
    (memory, own)
}

/// `memory`'s files with nothing in them that 0.12.0 doesn't write.
fn as_0_12_0_wrote_them(memory: &MemoryFile) -> MemoryFile {
    let mut kept = memory.kept().unwrap();
    for layer in kept["layers"].as_object_mut().unwrap().values_mut() {
        let layer = layer.as_object_mut().unwrap();
        layer.remove("whose_now");
        for state in layer
            .get_mut("before")
            .into_iter()
            .flat_map(|b| b.as_array_mut().unwrap())
        {
            let state = state.as_object_mut().unwrap();
            state.remove("whose");
            state.remove("made_anew");
            state.remove("after_a_gap");
            state.remove("replaced_whole");
        }
    }
    MemoryFile::holding(memory.stored().unwrap()).with_kept(kept)
}

#[test]
fn moved_to_the_front_of_the_file_it_comes_back() {
    let (memory, own) = replaced_and_changed_elsewhere();
    let mut kept = memory.kept().unwrap();
    let states = kept["layers"][PROFILE]["before"].as_array_mut().unwrap();
    let at = states
        .iter()
        .position(|state| same(&state["state"]["workflow"], &own))
        .unwrap();
    assert_eq!(at, 1);
    let state = states.remove(at);
    states.insert(0, state);
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    let _ = crate::settings::load(&memory);
    assert!(same(&one_press(&memory, &profile_scope()), &own));
    assert!(page_of(&memory, &profile_scope()).runs);
}

#[test]
fn a_new_end_in_the_defaults_leaves_the_built_one_what_is_previous() {
    let (memory, own) = replaced_and_changed_elsewhere();
    let before = workflow_in(&memory, &profile_scope());
    assert!(same(&one_press(&memory, &profile_scope()), &own));
    assert!(page_of(&memory, &profile_scope()).runs);
    // The next presses go to and fro.
    assert!(same(&one_press(&memory, &profile_scope()), &before));
    assert!(same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn also_after_the_end_is_gone_again_and_after_a_restart() {
    for restart in [false, true] {
        let (mut memory, own) = replaced_and_changed_elsewhere();
        let again = |memory: &mut MemoryFile| {
            if restart {
                *memory = restarted(memory);
            }
        };
        again(&mut memory);
        end_gone(&memory, &Scope::Defaults, SECOND_END);
        again(&mut memory);
        assert!(same(&one_press(&memory, &profile_scope()), &own));
    }
}

#[test]
fn many_changes_of_the_defaults_never_push_it_out() {
    let (mut memory, own) = replaced_and_changed_elsewhere();
    for n in 0..12 {
        let id = format!("end_17953079301{n:02}");
        end_in_the_list(&memory, &Scope::Defaults, &id, ["f8", "f9", "f10"][n % 3]);
        end_gone(&memory, &Scope::Defaults, &id);
        memory = restarted(&memory);
    }
    let kept = crate::settings::kept_workflows(&memory).unwrap();
    assert!(kept.layers[PROFILE].before.len() <= STATES_KEPT);
    assert!(same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn a_built_one_the_defaults_replaced_themselves_stays_previous_too() {
    let memory = with_profile();
    let own = built(&memory, &profile_scope(), 700);
    for (n, keys) in ["f6", "f8", "f9", "f10", "f7", "f4"]
        .into_iter()
        .enumerate()
    {
        end_in_the_list(
            &memory,
            &Scope::Defaults,
            &format!("end_179530793020{n}"),
            keys,
        );
    }
    mode_of_the_defaults(&memory, PostProcessMode::Always);
    mode_of_the_defaults(&memory, PostProcessMode::Never);
    let memory = restarted(&memory);
    assert!(same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn a_profile_s_end_of_its_own_comes_back_as_built_after_many_new_ones_of_the_defaults() {
    let memory = with_profile();
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let own = workflow_in(&memory, &profile_scope());
    for (n, keys) in ["f6", "f8", "f9", "f10", "f4", "f3"]
        .into_iter()
        .enumerate()
    {
        end_in_the_list(
            &memory,
            &Scope::Defaults,
            &format!("end_179530793020{n}"),
            keys,
        );
    }
    assert!(same(
        &one_press(&restarted(&memory), &profile_scope()),
        &own
    ));
}

#[test]
fn each_of_two_profiles_gets_its_own_back() {
    let memory = with_profile();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        let other = crate::profiles::Profile::new(OTHER, "Other", values);
        settings.profiles.push(other);
        Ok(())
    })
    .unwrap();
    let own = built(&memory, &profile_scope(), 700);
    let others = built(&memory, &other_scope(), 900);
    template(&memory, &profile_scope(), Template::SeparateKeys);
    template(&memory, &other_scope(), Template::OneKeyAsSpoken);
    end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
    end_gone(&memory, &Scope::Defaults, SECOND_END);
    let memory = restarted(&memory);
    assert!(same(&one_press(&memory, &profile_scope()), &own));
    assert!(same(&one_press(&memory, &other_scope()), &others));
    assert!(same(&workflow_in(&memory, &profile_scope()), &own));
}

#[test]
fn two_templates_one_after_the_other_leave_it_previous() {
    let memory = with_profile();
    let own = built(&memory, &profile_scope(), 700);
    let mut last = Value::Null;
    for n in 0..8 {
        last = template(&memory, &profile_scope(), Template::ALL[n % 3]);
    }
    assert!(same(&one_press(&copy_of(&memory), &profile_scope()), &own));
    taken_back(&memory, &last);
    assert!(same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn templates_taken_back_one_by_one_end_at_it_and_leave_what_was_before_it() {
    let memory = with_profile();
    hold_ms(&memory, &profile_scope(), 700);
    let undos: Vec<Value> = (0..8)
        .map(|n| template(&memory, &profile_scope(), Template::ALL[n % 3]))
        .collect();
    for undo in undos.iter().rev() {
        taken_back(&memory, undo);
    }
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
    // More templates than states are kept: that it followed the defaults
    // before is gone, and no template is left in its place.
    assert_eq!(offered(&memory, &profile_scope()), None);
}

#[test]
fn undoing_the_change_of_the_defaults_leaves_what_was_kept() {
    let memory = with_profile();
    let own = built(&memory, &profile_scope(), 700);
    // A template with an end of the profile's own beside it.
    template(&memory, &profile_scope(), Template::SeparateKeys);
    end_in_the_list(&memory, &profile_scope(), "end_1795307930036", "f7");
    let ends = workflow_in(&memory, &profile_scope());
    let before = crate::settings::kept_workflows(&memory).unwrap();
    let edit = json!({ "op": "set_hold_ms", "ms": 800 });
    let done = edited(&memory, &Scope::Defaults, edit);
    edited(&memory, &Scope::Defaults, done.undo.unwrap());
    let undo = template(&memory, &Scope::Defaults, Template::OneKeyAsSpoken);
    taken_back(&memory, &undo);
    assert!(same(&workflow_in(&memory, &profile_scope()), &ends));
    let after = crate::settings::kept_workflows(&memory).unwrap();
    assert_eq!(after.layers[PROFILE].before, before.layers[PROFILE].before);
    template(&memory, &profile_scope(), Template::SeparateKeys);
    assert!(same(&one_press(&memory, &profile_scope()), &ends));
    assert!(!same(&ends, &own));
}

#[test]
fn files_of_0_12_0_offer_the_built_one_too() {
    // As 0.12.0 kept them: each state one more, the newest first.
    let (memory, own) = replaced_and_changed_elsewhere();
    let mut made_anew = memory.kept().unwrap()["layers"][PROFILE]["before"][0].clone();
    let page = crate::settings::load(&memory);
    let profile = &page.profiles[0];
    made_anew["state"]["workflow"] = json!(profile.values.workflow);
    made_anew["state"]["lists"]["end_keys"] = json!(profile.values.end_keys);
    end_gone(&memory, &Scope::Defaults, SECOND_END);
    let memory = as_0_12_0_wrote_them(&memory);
    assert!(same(&one_press(&copy_of(&memory), &profile_scope()), &own));
    let mut kept = memory.kept().unwrap();
    let states = kept["layers"][PROFILE]["before"].as_array_mut().unwrap();
    states.retain(|state| state["state"]["lists"] != made_anew["state"]["lists"]);
    states.insert(0, made_anew);
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    let _ = crate::settings::load(&memory);
    assert!(same(&one_press(&copy_of(&memory), &profile_scope()), &own));
    // And they stay so once this version writes them.
    for n in 0..6 {
        let id = format!("end_17953079301{n:02}");
        end_in_the_list(&memory, &Scope::Defaults, &id, "f9");
        end_gone(&memory, &Scope::Defaults, &id);
    }
    assert!(same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn a_file_of_before_the_states_offers_the_built_one_too() {
    // Only the workflows the lists replaced, as a version before 0.12.0.
    let memory = with_profile();
    let own = built(&memory, &profile_scope(), 700);
    let memory = end_by_an_older_app(&memory, SECOND_END, "f6");
    let mut kept = memory.kept().unwrap();
    kept["layers"][PROFILE]
        .as_object_mut()
        .unwrap()
        .remove("before");
    kept["layers"][PROFILE]
        .as_object_mut()
        .unwrap()
        .remove("whose_now");
    let memory = MemoryFile::holding(memory.stored().unwrap()).with_kept(kept);
    for n in 0..7 {
        template(&memory, &profile_scope(), Template::ALL[n % 3]);
        let id = format!("end_17953079301{n:02}");
        end_in_the_list(&memory, &Scope::Defaults, &id, "f9");
        end_gone(&memory, &Scope::Defaults, &id);
    }
    let kept = crate::settings::kept_workflows(&memory).unwrap();
    let layer = &kept.layers[PROFILE];
    let mut replaced = layer.earlier.iter().chain(&layer.older);
    assert!(replaced.any(|earlier| same(&earlier.workflow, &own)));
    let offered = crate::workflow::stored::previous(
        &crate::settings::load(&memory),
        Some(&kept),
        PROFILE,
        platform(),
    );
    assert!(same(offered.unwrap().workflow().unwrap(), &own));
}

#[test]
fn a_change_made_by_hand_since_is_never_passed_over() {
    let (memory, own) = replaced_and_changed_elsewhere();
    let done = hold_ms(&memory, &profile_scope(), 900);
    let newer = workflow_in(&memory, &profile_scope());
    // One change by hand after the template doesn't take the place of what
    // the template replaced, and the next press leads back to that change.
    let trial = copy_of(&memory);
    assert!(same(&one_press(&trial, &profile_scope()), &own));
    assert!(same(&one_press(&trial, &profile_scope()), &newer));
    // The change taken back, the built one is offered as before it.
    let undone = copy_of(&memory);
    edited(&undone, &profile_scope(), done.undo.unwrap());
    assert!(same(&one_press(&undone, &profile_scope()), &own));
    // Another end of the defaults goes into the newer one, which runs on:
    // what the template replaced is offered as before.
    end_in_the_list(&memory, &Scope::Defaults, "end_1795307930037", "f9");
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 900);
    assert!(same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn what_comes_back_post_processes_only_where_it_did_when_built() {
    let memory = with_profile();
    mode_of_the_defaults(&memory, PostProcessMode::Never);
    let own = built(&memory, &profile_scope(), 700);
    template(&memory, &profile_scope(), Template::OneKeyTapPostProcesses);
    end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
    mode_of_the_defaults(&memory, PostProcessMode::Always);
    let back = one_press(&restarted(&memory), &profile_scope());
    assert!(same(&back, &own));
    assert!(
        !back.to_string().contains(r#""do":"post_process"#),
        "{back}"
    );
}

fn reset(memory: &MemoryFile, fields: &[&str]) {
    let fields: Vec<String> = fields.iter().map(|field| field.to_string()).collect();
    crate::settings::update(memory, |settings| {
        crate::profile_layers::reset_values(settings, PROFILE, &fields)
    })
    .unwrap();
}

#[test]
fn a_reset_and_the_next_changes_go_into_what_was_built() {
    let memory = with_profile();
    let end = "end_1795307930036";
    end_in_the_list(&memory, &profile_scope(), end, "f7");
    let own = built(&memory, &profile_scope(), 700);
    reset(&memory, &["end_keys"]);
    assert!(same(&one_press(&copy_of(&memory), &profile_scope()), &own));
    let but_the_end = workflow_in(&memory, &profile_scope());
    // The lists again and again, here and in the defaults.
    for n in 0..6 {
        let more = format!("end_17953079301{n:02}");
        end_in_the_list(&memory, &profile_scope(), &more, "f9");
        end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
        reset(&memory, &["end_keys"]);
        end_gone(&memory, &Scope::Defaults, SECOND_END);
        let memory = restarted(&memory);
        assert!(same(&workflow_in(&memory, &profile_scope()), &but_the_end));
    }
    // What is built then is what counts.
    let newer = built(&memory, &profile_scope(), 900);
    end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6");
    assert!(same(&one_press(&memory, &profile_scope()), &newer));
}

#[test]
fn an_undo_elsewhere_never_drops_what_was_built_since() {
    use crate::profile_layers::taken_back::{adopt_entry_as_default, take_all_back, TakenValues};
    let memory = with_profile();
    crate::settings::update(&memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        let other = crate::profiles::Profile::new(OTHER, "Other", values);
        settings.profiles.push(other);
        Ok(())
    })
    .unwrap();
    end_in_the_list(&memory, &other_scope(), SECOND_END, "f6");
    let (before, after) = crate::settings::update(&memory, |settings| {
        adopt_entry_as_default(settings, OTHER, "end_keys", SECOND_END)
    })
    .unwrap();
    let taken = TakenValues::between(&before, &after, &[], platform());
    // The profile follows the defaults as before that change, but for this.
    let own = built(&memory, &profile_scope(), 700);
    crate::settings::update_made(&memory, MadeBy::TakenBack, |settings| {
        take_all_back(settings, &[taken], &[], platform())
    })
    .unwrap();
    let now = workflow_in(&memory, &profile_scope());
    assert!(same(&now, &own) || same(&one_press(&memory, &profile_scope()), &own));
}

#[test]
fn a_built_one_of_the_defaults_stays_as_it_is() {
    let memory = with_profile();
    let own = built(&memory, &Scope::Defaults, 700);
    for n in 0..7 {
        let id = format!("end_17953079301{n:02}");
        end_in_the_list(&memory, &Scope::Defaults, &id, "f9");
        end_gone(&memory, &Scope::Defaults, &id);
    }
    // An end that comes and goes leaves what is drawn as it was.
    assert!(same(&workflow_in(&memory, &Scope::Defaults), &own));
}

#[test]
fn the_starting_picture_of_the_defaults_is_nothing_a_person_built() {
    // Also where 0.12.0, which notes nothing of it, stored it, and beside
    // one that was built by the lists alone.
    for (by_0_12_0, drawn) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut memory = with_profile();
        match drawn {
            true => drop(built(&memory, &Scope::Defaults, 700)),
            false => end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f6"),
        }
        let own = workflow_in(&memory, &Scope::Defaults);
        started_over(&memory, &Scope::Defaults);
        template(&memory, &Scope::Defaults, Template::SeparateKeys);
        if by_0_12_0 {
            memory = as_0_12_0_wrote_them(&memory);
        }
        let back = one_press(&memory, &Scope::Defaults);
        assert!(same(&back, &own), "by 0.12.0: {by_0_12_0}, drawn: {drawn}");
    }
}
