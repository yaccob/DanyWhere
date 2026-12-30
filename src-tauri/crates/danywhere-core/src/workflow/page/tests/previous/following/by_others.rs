//! What a step elsewhere does to whether a profile follows: a new profile
//! made from the defaults follows them, and the defaults getting a profile's
//! switch of the names' check, or losing a shortcut it switched off, never
//! makes it follow them; getting that shortcut back leaves it switched off.

use super::*;
use crate::end_keys::EndKey;

const SWITCH: &str = "word_list_llm_check";

fn check_names(memory: &MemoryFile, scope: &Scope, check: bool) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::set_value(settings, scope, SWITCH, json!(check))
    })
    .unwrap();
}

/// A profile whose workflow is its own by its switch of the names' check
/// alone, which says `check`, beside a defaults' hold time of 600 ms.
fn own_by_its_switch(check: bool) -> MemoryFile {
    let memory = with_second_end();
    check_names(&memory, &Scope::Defaults, !check);
    check_names(&memory, &profile_scope(), check);
    hold_ms(&memory, &Scope::Defaults, 600);
    assert!(!says_it_follows(&memory));
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 300);
    memory
}

fn stays_its_own(memory: &MemoryFile) {
    for memory in [memory, &restarted(memory)] {
        assert!(!says_it_follows(memory));
        assert_eq!(page_of(memory, &profile_scope()).hold_ms, 300);
        hold_ms(memory, &Scope::Defaults, 700);
        assert_eq!(page_of(memory, &profile_scope()).hold_ms, 300);
        assert!(page_of(memory, &profile_scope()).runs);
    }
}

#[test]
fn a_new_profile_made_from_the_defaults_follows_their_changed_workflow() {
    let memory = with_profile();
    hold_ms(&memory, &Scope::Defaults, 600);
    let mut id = String::new();
    crate::settings::update(&memory, |settings| {
        id = crate::profiles::duplicate(settings, "default", "New", 1_795_300_000_200)?.id;
        Ok(())
    })
    .unwrap();
    let new = Scope::Profile { id };
    let follows = |memory: &MemoryFile| {
        let settings = crate::settings::load(memory);
        let view = crate::workflow::view::view(&settings, &new, platform(), false);
        view.unwrap().follows_defaults
    };
    assert!(follows(&memory));
    assert_eq!(page_of(&memory, &new).hold_ms, 600);
    hold_ms(&memory, &Scope::Defaults, 700);
    let memory = restarted(&memory);
    assert!(follows(&memory));
    assert_eq!(page_of(&memory, &new).hold_ms, 700);
}

#[test]
fn the_defaults_getting_a_profile_s_switch_leaves_it_its_own_workflow() {
    for check in [true, false] {
        let memory = own_by_its_switch(check);
        check_names(&memory, &Scope::Defaults, check);
        stays_its_own(&memory);
    }
}

#[test]
fn the_defaults_starting_picture_leaves_a_profile_with_its_switch_its_own_workflow() {
    let memory = own_by_its_switch(false);
    started_over(&memory, &Scope::Defaults);
    stays_its_own(&memory);
}

#[test]
fn a_template_of_the_defaults_that_takes_the_check_away_leaves_a_profile_its_own_workflow() {
    // One end of the defaults' doesn't check: once a template makes their
    // workflow anew, their switch goes off, as the profile's is.
    let memory = own_by_its_switch(false);
    let end = page_of(&memory, &Scope::Defaults)
        .exits
        .into_iter()
        .find(|exit| exit.keys.as_deref() == Some("f6") && exit.on == "press")
        .unwrap();
    let mut steps = end.steps.as_array().unwrap().clone();
    steps.retain(|step| step["do"] != json!("check_names"));
    assert_ne!(steps.len(), end.steps.as_array().unwrap().len());
    let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
    edited(&memory, &Scope::Defaults, edit);
    crate::settings::update_made(&memory, MadeBy::Anew, |settings| {
        let template = crate::workflow::templates::Template::SeparateKeys;
        apply_template(settings, &Scope::Defaults, template, platform()).map(|_| ())
    })
    .unwrap();
    let settings = crate::settings::load(&memory);
    let check = |scope: &Scope| values_of(&settings, scope).unwrap().word_list_llm_check;
    assert!(!check(&Scope::Defaults) && !check(&profile_scope()));
    stays_its_own(&memory);
}

#[test]
fn a_state_that_was_its_own_by_the_switch_alone_comes_back_as_its_own() {
    let memory = own_by_its_switch(true);
    started_over(&memory, &profile_scope());
    assert!(says_it_follows(&memory));
    check_names(&memory, &Scope::Defaults, true);
    brought_back(&memory, &profile_scope()).unwrap();
    stays_its_own(&memory);
}

#[test]
fn a_profile_that_gives_its_switch_back_follows_again() {
    // Its own step, on the page of the word lists.
    let memory = own_by_its_switch(true);
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_values(settings, PROFILE, &[SWITCH.to_string()])
    })
    .unwrap();
    assert!(says_it_follows(&memory));
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600);
    // And so does one whose switch became the default.
    let memory = own_by_its_switch(true);
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::adopt_as_default(settings, PROFILE, SWITCH)
    })
    .unwrap();
    assert!(says_it_follows(&memory));
}

#[test]
fn undoing_a_change_beside_the_same_switch_brings_the_profile_s_own_back() {
    let memory = own_by_its_switch(true);
    check_names(&memory, &Scope::Defaults, true);
    let done = hold_ms(&memory, &profile_scope(), 400);
    edited(&memory, &profile_scope(), done.undo.unwrap());
    stays_its_own(&memory);
}

/// Switches off the defaults' second end in the profile.
fn second_end_off(memory: &MemoryFile) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::remove_entry(settings, &profile_scope(), "end_keys", SECOND_END)
    })
    .unwrap();
}

#[test]
fn the_defaults_losing_a_shortcut_a_profile_switched_off_leaves_it_its_own_workflow() {
    let memory = with_second_end();
    second_end_off(&memory);
    assert!(!says_it_follows(&memory));
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::remove_entry(settings, &Scope::Defaults, "end_keys", SECOND_END)
    })
    .unwrap();
    stays_its_own(&memory);
}

#[test]
fn a_profile_that_takes_a_shortcut_of_the_defaults_back_follows_again() {
    let memory = with_second_end();
    second_end_off(&memory);
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_entry(settings, PROFILE, "end_keys", SECOND_END)
    })
    .unwrap();
    assert!(says_it_follows(&memory));
}

fn holds_in(memory: &MemoryFile, scope: &Scope) -> Vec<EndKey> {
    let settings = crate::settings::load(memory);
    values_of(&settings, scope).unwrap().hold_keys
}

/// The state before brought back in the defaults: the profile's drawing takes
/// neither the one nor the other, so it keeps the shortcuts it had, and the
/// defaults' state comes back all the same.
#[test]
fn the_defaults_get_a_shortcut_back_a_profile_switched_off_and_lose_one_it_follows() {
    for system in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        crate::settings::on_system(system, || {
            let memory = with_profile();
            let factory = holds_in(&memory, &Scope::Defaults);
            let hold = |id: &str, keys: &str| EndKey {
                id: id.to_string(),
                shortcut: keys.to_string(),
                ..factory[0].clone()
            };
            let switched_off = hold("hold_1795307930061", "ctrl+f6");
            let followed = hold("hold_1795307930062", "ctrl+f8");
            let defaults_get = |more: &EndKey| {
                let holds: Vec<&EndKey> = factory.iter().chain([more]).collect();
                let holds = serde_json::to_value(holds).unwrap();
                crate::settings::update(&memory, |settings| {
                    let scope = Scope::Defaults;
                    crate::profile_layers::set_value(settings, &scope, "hold_keys", holds)
                })
                .unwrap();
            };
            defaults_get(&switched_off);
            crate::settings::update(&memory, |settings| {
                let (scope, id) = (profile_scope(), &switched_off.id);
                crate::profile_layers::remove_entry(settings, &scope, "hold_keys", id)
            })
            .unwrap();
            defaults_get(&followed);
            hold_ms(&memory, &profile_scope(), 700);
            let had = holds_in(&memory, &profile_scope());
            let drawn = workflow_in(&memory, &profile_scope());
            assert!(had.contains(&followed) && !had.contains(&switched_off));

            let back = brought_back(&memory, &Scope::Defaults);
            assert_eq!(back.err(), None, "{system:?}");
            let memory = restarted(&memory);
            assert!(holds_in(&memory, &Scope::Defaults).contains(&switched_off));
            assert_eq!(holds_in(&memory, &profile_scope()), had, "{system:?}");
            assert!(same(&workflow_in(&memory, &profile_scope()), &drawn));
            assert!(page_of(&memory, &profile_scope()).runs, "{system:?}");
        });
    }
}
