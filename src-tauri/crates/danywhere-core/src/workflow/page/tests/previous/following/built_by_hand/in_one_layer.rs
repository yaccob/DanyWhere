//! A template and a change after it in one and the same layer, and a template
//! in a profile that followed the defaults: what the template took is still
//! one press of "Previous State" away, and the next press leads back.

use super::*;

/// What changes `scope` after a template, by its lists or in the diagram.
const CHANGES: [&str; 4] = ["new end", "mode", "hold time", "key renamed"];

fn change(memory: &MemoryFile, scope: &Scope, what: &str) {
    match what {
        "new end" => end_in_the_list(memory, scope, SECOND_END, "f9"),
        "mode" => crate::settings::update(memory, |settings| {
            let mode = json!(PostProcessMode::Always);
            crate::profile_layers::set_value(settings, scope, "post_process_mode", mode)
        })
        .map(|_| ())
        .unwrap(),
        "hold time" => drop(hold_ms(memory, scope, 450)),
        _ => {
            let values = values_of(&crate::settings::load(memory), scope).unwrap();
            let from = values.end_keys[0].shortcut.clone();
            edited(
                memory,
                scope,
                json!({ "op": "rename_key", "from": from, "to": "f8" }),
            );
        }
    }
}

/// One press gives `own`, the next what it replaced, the third `own` again.
fn to_and_fro(memory: &MemoryFile, scope: &Scope, own: &Value, case: &str) -> bool {
    let now = workflow_in(memory, scope);
    assert!(!same(&now, own), "{case}: nothing was replaced");
    let presses = [(); 3].map(|()| one_press(memory, scope));
    same(&presses[0], own) && same(&presses[1], &now) && same(&presses[2], own)
}

#[test]
fn a_template_and_changes_after_it_leave_the_built_one_a_press_away() {
    let mut lost = Vec::new();
    let one = Template::SeparateKeys;
    let mut cases = vec![
        // The lists make the template's workflow anew, and then once more or
        // by hand.
        (one, CHANGES[0], Some(CHANGES[1]), false),
        (one, CHANGES[0], Some(CHANGES[2]), false),
        // One written before the previous states had what they have now.
        (one, CHANGES[0], None, true),
        (one, CHANGES[2], None, true),
    ];
    // Each change after one template, and each template before one change.
    cases.extend(CHANGES.map(|change| (one, change, None, false)));
    let others = Template::ALL.into_iter().filter(|other| *other != one);
    cases.extend(others.map(|other| (other, CHANGES[0], None, false)));
    for scope in [Scope::Defaults, profile_scope()] {
        for (chosen, first, second, by_0_12_0) in cases.iter().copied() {
            let case = format!("{scope:?}, {chosen:?}, {first}, {second:?}, {by_0_12_0}");
            let mut memory = with_profile();
            let own = built(&memory, &scope, 700);
            if by_0_12_0 {
                memory = as_0_12_0_wrote_them(&memory);
            }
            template(&memory, &scope, chosen);
            change(&memory, &scope, first);
            if let Some(second) = second {
                change(&memory, &scope, second);
            }
            if !to_and_fro(&restarted(&memory), &scope, &own, &case) {
                lost.push(case);
            }
        }
    }
    assert!(lost.is_empty(), "{} lost: {lost:#?}", lost.len());
}

#[test]
fn a_profile_that_followed_the_defaults_follows_them_again() {
    let mut lost = Vec::new();
    for chosen in Template::ALL {
        for what in CHANGES {
            let memory = with_profile();
            built(&memory, &Scope::Defaults, 700);
            template(&memory, &profile_scope(), chosen);
            change(&memory, &Scope::Defaults, what);
            let memory = restarted(&memory);
            one_press(&memory, &profile_scope());
            let settings = crate::settings::load(&memory);
            let follows = !settings.profiles[0]
                .own
                .contains(crate::profiles::WORKFLOW_FIELD);
            let of_the_defaults = workflow_in(&memory, &Scope::Defaults);
            if !(follows && same(&workflow_in(&memory, &profile_scope()), &of_the_defaults)) {
                lost.push(format!("{chosen:?}, {what}"));
            }
        }
    }
    assert!(lost.is_empty(), "{} lost: {lost:#?}", lost.len());
}

#[test]
fn many_changes_by_hand_and_more_templates_never_push_it_out() {
    for scope in [Scope::Defaults, profile_scope()] {
        let mut memory = with_profile();
        let own = built(&memory, &scope, 700);
        template(&memory, &scope, Template::SeparateKeys);
        for n in 0..20 {
            hold_ms(&memory, &scope, 400 + n);
            memory = restarted(&memory);
        }
        assert!(to_and_fro(&copy_of(&memory), &scope, &own, "by hand"));
        let drawn = workflow_in(&memory, &scope);
        for n in 0..5 {
            template(&memory, &scope, Template::ALL[n % 3]);
            memory = restarted(&memory);
        }
        // Built from the template since, and replaced after `own`.
        assert!(to_and_fro(&memory, &scope, &drawn, "templates"));
    }
}

#[test]
fn templates_one_after_the_other_and_changes_by_hand_leave_it_offered() {
    for scope in [Scope::Defaults, profile_scope()] {
        let memory = with_profile();
        let own = built(&memory, &scope, 700);
        for n in 0..5 {
            template(&memory, &scope, Template::ALL[n % 3]);
        }
        for n in 0..20 {
            hold_ms(&memory, &scope, 400 + n);
        }
        assert!(to_and_fro(&restarted(&memory), &scope, &own, "both"));
    }
}

#[test]
fn what_is_drawn_twice_after_a_template_leaves_the_built_one_offered() {
    let memory = with_profile();
    let own = built(&memory, &Scope::Defaults, 700);
    template(&memory, &Scope::Defaults, Template::SeparateKeys);
    hold_ms(&memory, &Scope::Defaults, 450);
    hold_ms(&memory, &Scope::Defaults, 900);
    assert!(same(&one_press(&memory, &Scope::Defaults), &own));
}

/// What a template drew takes a new end of the defaults in, so the profile's
/// own comes back with that end, the only thing that is new in it: once the
/// defaults lose the end, it is as the person left it.
#[test]
fn lists_of_its_own_the_defaults_changed_come_back_before_older_ones() {
    let mut lost = Vec::new();
    for chosen in Template::ALL {
        for again in [None, Some(Template::SeparateKeys)] {
            let memory = with_profile();
            end_in_the_list(&memory, &profile_scope(), "end_own", "f5");
            template(&memory, &profile_scope(), chosen);
            end_in_the_list(&memory, &profile_scope(), "end_own", "f7");
            let as_left = workflow_in(&memory, &profile_scope());
            end_in_the_list(&memory, &Scope::Defaults, SECOND_END, "f8");
            let own = workflow_in(&memory, &profile_scope());
            assert!(!same(&own, &as_left), "{chosen:?}: the end isn't in it");
            match again {
                Some(again) => drop(template(&memory, &profile_scope(), again)),
                None => started_over(&memory, &profile_scope()),
            }
            let memory = restarted(&memory);
            let comes_back = to_and_fro(&memory, &profile_scope(), &own, "lists");
            end_gone(&memory, &Scope::Defaults, SECOND_END);
            let but_the_end = same(&workflow_in(&memory, &profile_scope()), &as_left);
            if !(comes_back && but_the_end) {
                lost.push(format!(
                    "{chosen:?}, {again:?}, {comes_back}, {but_the_end}"
                ));
            }
        }
    }
    assert!(lost.is_empty(), "{} lost: {lost:#?}", lost.len());
}

#[test]
fn the_app_s_hold_time_changed_between_presses_leaves_them_going_to_and_fro() {
    let memory = with_profile();
    let own = built(&memory, &profile_scope(), 700);
    end_in_the_list(&memory, &profile_scope(), "end_own", "f7");
    assert!(same(&one_press(&memory, &profile_scope()), &own));
    crate::settings::update(&memory, |settings| {
        settings.hold_threshold_ms += 100;
        Ok(())
    })
    .unwrap();
    let by_lists = one_press(&memory, &profile_scope());
    assert!(!same(&by_lists, &own));
    assert!(same(&one_press(&memory, &profile_scope()), &own));
    assert!(same(&one_press(&memory, &profile_scope()), &by_lists));
}
