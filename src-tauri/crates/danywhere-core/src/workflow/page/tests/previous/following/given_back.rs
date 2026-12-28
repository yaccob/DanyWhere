//! A change that takes the last thing of its own from a profile: before it
//! follows the defaults' workflow, the window asks, naming what comes from
//! there, but only where something else goes along.

use super::*;
use crate::workflow::stored::ReplacedWorkflows;

const SWITCH: &str = "word_list_llm_check";
const OWN_END: &str = "end_1795307930036";

fn asked(memory: &MemoryFile, planned: &[PlannedChange]) -> ReplacedWorkflows {
    let kept = crate::settings::kept_workflows(memory);
    let settings = crate::settings::load(memory);
    replaced_by(&settings, kept.as_ref(), planned, platform())
}

fn set(memory: &MemoryFile, scope: &Scope, field: &str, value: Value) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::set_value(settings, scope, field, value)
    })
    .unwrap();
}

fn reset_of(field: &str) -> PlannedChange {
    PlannedChange::ResetValues {
        id: PROFILE.to_string(),
        fields: vec![field.to_string()],
    }
}

fn reset(memory: &MemoryFile, field: &str) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::reset_values(settings, PROFILE, &[field.to_string()])
    })
    .unwrap();
}

/// The one profile asked about, by its hold time and the one that comes.
fn hold_times(asked: &ReplacedWorkflows) -> Vec<(&str, u32, Option<u32>)> {
    let follows = asked.follows.iter();
    follows
        .map(|one| (one.profile.as_str(), one.hold_ms, one.changes.hold_ms))
        .collect()
}

type Own = fn(&MemoryFile);

/// Each way a profile's lists or switch make its workflow its own, with the
/// field that says it.
const OWN: [(&str, Own); 4] = [
    ("end_keys", |memory| {
        end_in_the_list(memory, &profile_scope(), OWN_END, "f7")
    }),
    ("end_keys", |memory| {
        crate::settings::update(memory, |settings| {
            crate::profile_layers::remove_entry(settings, &profile_scope(), "end_keys", SECOND_END)
        })
        .unwrap();
    }),
    ("post_process_mode", |memory| {
        set(
            memory,
            &profile_scope(),
            "post_process_mode",
            json!("always"),
        )
    }),
    (SWITCH, |memory| {
        let check = crate::settings::load(memory).word_list_llm_check;
        set(memory, &profile_scope(), SWITCH, json!(!check))
    }),
];

#[test]
fn giving_the_last_of_its_own_back_asks_where_the_hold_time_goes_along() {
    for (field, own) in OWN {
        let memory = with_second_end();
        own(&memory);
        hold_ms(&memory, &Scope::Defaults, 600);
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 300, "{field}");
        let before = state_of(&memory);
        let planned = [
            reset_of(field),
            PlannedChange::ResetProfile {
                id: PROFILE.to_string(),
            },
        ];
        for planned in planned {
            let asked = asked(&memory, &[planned]);
            assert_eq!(
                hold_times(&asked),
                [(PROFILE, 300, Some(600))],
                "{field}: {asked:#?}"
            );
            let changes = &asked.follows[0].changes;
            // What goes on purpose isn't named with it.
            assert_eq!(changes.keys, Vec::<String>::new(), "{field}");
            assert_eq!((changes.mode, changes.otherwise), (None, false), "{field}");
            // Its lists made its workflow: none the person changed is lost.
            assert_eq!(asked.layers, Vec::<String>::new(), "{field}");
        }
        // Asking changes nothing, and undoing the change brings back all.
        assert_eq!(state_of(&memory), before, "{field}");
        let undo = asked(&memory, &[reset_of(field)]).undo;
        reset(&memory, field);
        assert!(says_it_follows(&memory), "{field}");
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600, "{field}");
        crate::settings::update_made(&memory, MadeBy::TakenBack, |settings| {
            crate::workflow::page::undo_template(settings, &undo)
        })
        .unwrap();
        assert!(!says_it_follows(&memory), "{field}");
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 300, "{field}");
    }
}

#[test]
fn an_end_of_its_own_removed_as_the_last_asks_too() {
    let memory = with_profile();
    end_in_the_list(&memory, &profile_scope(), OWN_END, "f7");
    hold_ms(&memory, &Scope::Defaults, 600);
    let asked = asked(
        &memory,
        &[PlannedChange::RemoveEntry {
            scope: profile_scope(),
            field: "end_keys".to_string(),
            entry_id: OWN_END.to_string(),
        }],
    );
    assert_eq!(hold_times(&asked), [(PROFILE, 300, Some(600))]);
}

#[test]
fn nothing_is_asked_where_nothing_else_of_its_own_goes() {
    for (field, own) in OWN {
        // The defaults' workflow is what their lists make, so what the
        // profile gives back is all that changes in it.
        let memory = with_second_end();
        own(&memory);
        let asked = asked(&memory, &[reset_of(field)]);
        assert!(asked.is_empty(), "{field}: {asked:#?}");
        assert_eq!(asked.undo, json!([]), "{field}");
    }
}

#[test]
fn nothing_is_asked_while_the_profile_keeps_a_workflow_of_its_own() {
    let memory = with_second_end();
    end_in_the_list(&memory, &profile_scope(), OWN_END, "f7");
    set(
        &memory,
        &profile_scope(),
        "post_process_mode",
        json!("always"),
    );
    hold_ms(&memory, &Scope::Defaults, 600);
    assert!(asked(&memory, &[reset_of("post_process_mode")]).is_empty());
    let both = [reset_of("post_process_mode"), reset_of("end_keys")];
    assert_eq!(
        hold_times(&asked(&memory, &both)),
        [(PROFILE, 300, Some(600))]
    );
}

#[test]
fn a_switch_given_back_beside_a_changed_workflow_asks_nothing_and_keeps_it() {
    // With the switch its workflow became a copy of the defaults' changed
    // one, which stays its own without it.
    for check in [true, false] {
        let memory = with_second_end();
        set(&memory, &Scope::Defaults, SWITCH, json!(!check));
        hold_ms(&memory, &Scope::Defaults, 600);
        set(&memory, &profile_scope(), SWITCH, json!(check));
        hold_ms(&memory, &Scope::Defaults, 700);
        let given_back = asked(&memory, &[reset_of(SWITCH)]);
        assert!(given_back.is_empty(), "{given_back:#?}");
        reset(&memory, SWITCH);
        assert!(!says_it_follows(&memory));
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 600);
    }
}

#[test]
fn the_keys_that_do_something_else_in_the_defaults_are_named() {
    let memory = with_second_end();
    end_in_the_list(&memory, &profile_scope(), OWN_END, "f7");
    let end = page_of(&memory, &Scope::Defaults)
        .exits
        .into_iter()
        .find(|exit| exit.keys.as_deref() == Some("f6") && exit.on == "press")
        .unwrap();
    let steps = steps_with_key(&end.steps, true);
    let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
    edited(&memory, &Scope::Defaults, edit);
    let asked = asked(&memory, &[reset_of("end_keys")]);
    assert_eq!(hold_times(&asked), [(PROFILE, 300, None)]);
    assert_eq!(asked.follows[0].changes.keys, ["f6"]);
}

#[test]
fn a_workflow_changed_by_hand_is_named_as_replaced_with_what_comes_instead() {
    let memory = with_second_end();
    end_in_the_list(&memory, &profile_scope(), OWN_END, "f7");
    hold_ms(&memory, &profile_scope(), 400);
    // Its end alone goes from it; the workflow given up, the defaults' comes.
    assert!(asked(&memory, &[reset_of("end_keys")]).is_empty());
    let whole = PlannedChange::ResetValues {
        id: PROFILE.to_string(),
        fields: vec!["end_keys".to_string(), "workflow".to_string()],
    };
    let asked = asked(&memory, &[whole]);
    assert_eq!(asked.layers, [PROFILE]);
    assert_eq!(hold_times(&asked), [(PROFILE, 400, Some(300))]);
}

#[test]
fn a_switch_made_the_default_asks_where_the_defaults_workflow_does_otherwise() {
    let memory = with_second_end();
    set(&memory, &Scope::Defaults, SWITCH, json!(false));
    set(&memory, &profile_scope(), SWITCH, json!(true));
    hold_ms(&memory, &Scope::Defaults, 600);
    let planned = PlannedChange::UseAsDefault {
        id: PROFILE.to_string(),
        field: SWITCH.to_string(),
    };
    assert_eq!(
        hold_times(&asked(&memory, &[planned])),
        [(PROFILE, 300, Some(600))]
    );
}

#[test]
fn what_goes_before_a_refused_step_of_several_is_asked_about() {
    // Several changes come one after the other, as "Change the Default
    // Instead" sends them for an entry, and those before a refused one are
    // stored. ("Page to Defaults" is one change.)
    let memory = with_second_end();
    end_in_the_list(&memory, &profile_scope(), OWN_END, "f7");
    hold_ms(&memory, &Scope::Defaults, 600);
    let refused = PlannedChange::ResetEntry {
        id: PROFILE.to_string(),
        field: SWITCH.to_string(),
        entry_id: OWN_END.to_string(),
    };
    let planned = [reset_of("end_keys"), refused.clone()];
    assert_eq!(
        hold_times(&asked(&memory, &planned)),
        [(PROFILE, 300, Some(600))]
    );
    // Where the first one is refused, nothing is made.
    assert!(asked(&memory, &[refused]).is_empty());
}

#[test]
fn a_change_of_several_steps_is_asked_about_as_it_is_stored() {
    // Without post-processing an instruction shortcut does nothing, so the
    // workflow changed by hand outlives both steps, made one by one.
    let memory = with_profile();
    let check = crate::settings::load(&memory).word_list_llm_check;
    set(
        &memory,
        &Scope::Defaults,
        "post_process_mode",
        json!("never"),
    );
    set(&memory, &profile_scope(), SWITCH, json!(!check));
    // The defaults hold a key of their own, on whose combination the profile
    // puts its instruction shortcut: Linux takes one only on a start or hold
    // shortcut's combination.
    let settings = crate::settings::load(&memory);
    let mut entry = serde_json::to_value(&settings.instruction_keys[0]).unwrap();
    entry["shortcut"] = json!("f8");
    let mut put = |scope: Scope, list: &str, id: &str| {
        entry["id"] = json!(id);
        crate::settings::update(&memory, |settings| {
            crate::profile_layers::set_entry(settings, &scope, list, id, entry.clone())
        })
        .unwrap();
    };
    put(Scope::Defaults, "hold_keys", "hold_f8");
    put(profile_scope(), "instruction_keys", "ins_own");
    hold_ms(&memory, &profile_scope(), 400);
    let entry_reset = PlannedChange::ResetEntry {
        id: PROFILE.to_string(),
        field: "instruction_keys".to_string(),
        entry_id: "ins_own".to_string(),
    };
    let said = asked(&memory, &[reset_of(SWITCH), entry_reset]);
    reset(&memory, SWITCH);
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_entry(settings, PROFILE, "instruction_keys", "ins_own")
    })
    .unwrap();
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 400);
    assert!(said.is_empty(), "{said:#?}");
}

#[test]
fn a_key_that_goes_on_doing_the_same_is_not_named() {
    let memory = with_second_end();
    let check = crate::settings::load(&memory).word_list_llm_check;
    set(&memory, &profile_scope(), SWITCH, json!(!check));
    // By hand, one end of the defaults does what the profile's did.
    let theirs = page_of(&memory, &profile_scope());
    let ours = page_of(&memory, &Scope::Defaults);
    let end = |page: &crate::workflow::page::WorkflowEditing| {
        let mut ends = page.exits.iter().filter(|exit| {
            exit.on == "press"
                && rests(&page.exits, exit.to)
                && exit.steps[0]["do"] == json!("stop_recording")
        });
        let end = ends.next().expect("an end by a key");
        (end.id.clone(), end.keys.clone().unwrap(), end.steps.clone())
    };
    let ((_, key, steps), (exit, same_key, before)) = (end(&theirs), end(&ours));
    assert_eq!(key, same_key);
    assert_ne!(steps, before);
    let change = json!({ "op": "set_steps_of_end", "exit": exit, "steps": steps });
    edited(&memory, &Scope::Defaults, change);
    let said = asked(&memory, &[reset_of(SWITCH)]);
    let named = said.follows.iter().flat_map(|one| &one.changes.keys);
    assert_eq!(
        named.collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "{said:#?}"
    );
    // What does change beside it is still named.
    hold_ms(&memory, &Scope::Defaults, 600);
    let said = asked(&memory, &[reset_of(SWITCH)]);
    assert_eq!(hold_times(&said), [(PROFILE, 300, Some(600))]);
    assert_eq!(said.follows[0].changes.keys, Vec::<String>::new());
}
