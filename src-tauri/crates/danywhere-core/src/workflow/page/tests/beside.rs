//! The keys of a changed workflow beside the other shortcuts, on every way
//! they could meet: a change of the defaults' workflow that a profile
//! follows, a shortcut set onto a key a changed workflow has, a key an
//! old file already shares, an earlier workflow restored; and a profile's
//! starting picture where only its workflow was its own.

use super::*;

mod reset_refused;

const PROFILE: &str = "profile_1795300000001";

fn profile_scope() -> Scope {
    Scope::Profile {
        id: PROFILE.to_string(),
    }
}

/// A profile that follows the defaults' lists and workflow.
fn with_profile(memory: &MemoryFile) {
    crate::settings::update(memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings
            .profiles
            .push(crate::profiles::Profile::new(PROFILE, "Follows", values));
        Ok(())
    })
    .unwrap();
}

/// Sets cancel in `scope` to `keys` through the layers' own way.
fn cancel_on(
    settings: &mut crate::settings::AppSettings,
    scope: &Scope,
    keys: &str,
) -> Result<(), String> {
    let values = match scope {
        Scope::Defaults => crate::profiles::default_values(settings),
        Scope::Profile { id } => settings
            .profiles
            .iter()
            .find(|p| &p.id == id)
            .unwrap()
            .values
            .clone(),
    };
    let mut cancel = values.bindings["cancel"].clone();
    cancel.current_binding = keys.to_string();
    crate::profile_layers::set_entry(
        settings,
        scope,
        "bindings",
        "cancel",
        serde_json::to_value(cancel).unwrap(),
    )
}

#[test]
fn a_key_of_a_following_profile_s_own_cancel_is_refused_in_the_defaults() {
    let memory = fresh();
    with_profile(&memory);
    crate::settings::update(&memory, |settings| {
        cancel_on(settings, &profile_scope(), "f9")
    })
    .unwrap();
    let page = page_of(&memory, &profile_scope());
    assert!(!page.changed, "it still follows the defaults' workflow");
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    let before = serde_json::to_value(crate::settings::load(&memory)).unwrap();
    for edit in [end_on(&end, "f9"), own_start_on(&end, "f9")] {
        let refused = change(&memory, &Scope::Defaults, edit.clone()).expect_err(&edit.to_string());
        assert!(
            refused.starts_with("key-of-shortcut:cancel:")
                && refused.ends_with(&format!("@{PROFILE}")),
            "{refused}"
        );
        assert_eq!(
            serde_json::to_value(crate::settings::load(&memory)).unwrap(),
            before,
            "nothing is stored"
        );
    }
}

#[test]
fn cancel_set_onto_a_key_of_a_changed_workflow_is_refused() {
    let memory = fresh();
    with_profile(&memory);
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(&memory, &Scope::Defaults, own_start_on(&end, "ctrl+f9")).unwrap();
    change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    for (scope, keys) in [
        (Scope::Defaults, "ctrl+f9"),
        (Scope::Defaults, "ctrl+f10"),
        (profile_scope(), "ctrl+f9"),
        (profile_scope(), "ctrl+f10"),
    ] {
        let refused =
            crate::settings::update(&memory, |settings| cancel_on(settings, &scope, keys))
                .expect_err(&format!("{scope:?} {keys}"));
        assert!(refused.starts_with("conflict:workflow:"), "{refused}");
    }
    // A free key still goes.
    crate::settings::update(&memory, |settings| {
        cancel_on(settings, &Scope::Defaults, "ctrl+f11")
    })
    .unwrap();
}

#[test]
fn a_key_an_old_file_shares_with_cancel_takes_no_further_exit() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    // As an older file may hold it: cancel on the key of that end.
    crate::settings::update(&memory, |settings| {
        let mut defaults = settings.default_values.clone().unwrap();
        defaults.bindings.get_mut("cancel").unwrap().current_binding = "ctrl+f10".to_string();
        defaults.apply_to(settings);
        settings.default_values = Some(defaults);
        Ok(())
    })
    .unwrap();
    // The end already there may stay as it is while the rest changes.
    change(
        &memory,
        &Scope::Defaults,
        json!({ "op": "set_hold_ms", "ms": 600 }),
    )
    .unwrap();
    // Another exit on that key is refused.
    let refused = change(&memory, &Scope::Defaults, own_start_on(&end, "ctrl+f10")).unwrap_err();
    assert!(refused.starts_with("key-of-shortcut:cancel:"), "{refused}");
}

#[test]
fn an_earlier_workflow_comes_back_only_where_its_keys_are_still_free() {
    let memory = fresh();
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(&memory, &Scope::Defaults, own_start_on(&end, "ctrl+f9")).unwrap();
    let mut settings = crate::settings::load(&memory);
    let mut kept: stored::Kept = serde_json::from_value(memory.kept().unwrap()).unwrap();
    // A change of the lists replaces it; it is kept to restore.
    let mut ends = crate::profiles::default_values(&settings).end_keys;
    let mut first = ends[0].clone();
    first.id = "end_1795307930099".to_string();
    first.shortcut = "f8".to_string();
    ends.insert(0, first);
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    kept = stored::settle(&mut settings, platform(), Some(&kept)).kept;
    assert_eq!(
        crate::workflow::stored::tests::replaced_in(&kept),
        [DEFAULT_PROFILE_ID]
    );
    // Meanwhile a whole app's shortcut took its key.
    settings
        .bindings
        .get_mut(crate::app_keys::PASTE_LAST_BINDING)
        .unwrap()
        .current_binding = "ctrl+f9".to_string();
    let before = (serde_json::to_value(&settings).unwrap(), kept.clone());
    let refused = crate::workflow::stored::tests::bring_back(
        &mut settings,
        &kept,
        DEFAULT_PROFILE_ID,
        platform(),
    )
    .unwrap_err();
    assert!(refused.starts_with("key-of-shortcut:"), "{refused}");
    assert_eq!(
        serde_json::to_value(&settings).unwrap(),
        before.0,
        "nothing changes"
    );
    assert_eq!(kept, before.1);
}

#[test]
fn a_profile_s_starting_picture_takes_back_a_workflow_changed_on_the_page() {
    let memory = fresh();
    with_profile(&memory);
    let end = press_end(&page_of(&memory, &profile_scope()));
    change(&memory, &profile_scope(), end_on(&end, "ctrl+f10")).unwrap();
    assert!(page_of(&memory, &profile_scope()).changed);
    assert_eq!(page_of(&memory, &profile_scope()).own_entries, 0);
    crate::settings::update(&memory, |settings| {
        start_over(settings, &profile_scope(), &factory_values(), platform())
    })
    .unwrap();
    let page = page_of(&memory, &profile_scope());
    assert!(!page.changed, "the change is gone");
    assert_eq!(page.exits, page_of(&memory, &Scope::Defaults).exits);
    // Read again, it stays gone; the changed one is kept to restore.
    let settings = crate::settings::load(&memory);
    assert!(!settings
        .profiles
        .iter()
        .find(|p| p.id == PROFILE)
        .unwrap()
        .own
        .contains("workflow"));
    let kept: stored::Kept = serde_json::from_value(memory.kept().unwrap()).unwrap();
    assert_eq!(
        crate::workflow::stored::tests::replaced_in(&kept),
        [PROFILE]
    );
}

/// Gives profile `PROFILE` an end key of its own on `keys`, so that its
/// lists, and with them its workflow, are its own; returns that end's id.
fn own_end_in_profile(memory: &MemoryFile, keys: &str) -> String {
    let id = "end_1795307930077".to_string();
    crate::settings::update(memory, |settings| {
        let mut ends = settings
            .profiles
            .iter()
            .find(|p| p.id == PROFILE)
            .unwrap()
            .values
            .end_keys
            .clone();
        let mut own = ends[0].clone();
        own.id = id.clone();
        own.shortcut = keys.to_string();
        ends.push(own);
        crate::profile_layers::set_value(
            settings,
            &profile_scope(),
            "end_keys",
            serde_json::to_value(&ends).unwrap(),
        )
    })
    .unwrap();
    id
}

#[test]
fn a_profile_that_comes_to_follow_a_changed_workflow_keeps_its_cancel_off_its_keys() {
    for way in ["reset_values", "reset_entry"] {
        let memory = fresh();
        with_profile(&memory);
        // Its own before the defaults' is changed: it has no copy of that.
        let own_end = own_end_in_profile(&memory, "f7");
        let end = press_end(&page_of(&memory, &Scope::Defaults));
        change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
        // Its own workflow has nothing on ctrl+f10, so cancel may go there.
        crate::settings::update(&memory, |settings| {
            cancel_on(settings, &profile_scope(), "ctrl+f10")
        })
        .unwrap();
        let before = memory.stored();
        // Taking its own end back makes it follow the defaults' workflow,
        // whose end lies on its cancel: refused, and nothing changes.
        let refused = crate::settings::update(&memory, |settings| match way {
            "reset_values" => {
                crate::profile_layers::reset_values(settings, PROFILE, &["end_keys".to_string()])
            }
            _ => crate::profile_layers::reset_entry(settings, PROFILE, "end_keys", &own_end),
        })
        .expect_err(way);
        assert!(refused.contains("conflict:workflow:"), "{way}: {refused}");
        assert_eq!(memory.stored(), before, "{way}: nothing is stored");
    }
}

#[test]
fn a_profile_that_comes_to_follow_a_changed_workflow_with_its_cancel_free_still_may() {
    let memory = fresh();
    with_profile(&memory);
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    own_end_in_profile(&memory, "f7");
    crate::settings::update(&memory, |settings| {
        cancel_on(settings, &profile_scope(), "ctrl+f11")
    })
    .unwrap();
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_values(settings, PROFILE, &["end_keys".to_string()])
    })
    .unwrap();
}

/// Profile `PROFILE` with a workflow of its own changed on the page (an
/// end on `ctrl+f11`) and its cancel on `ctrl+f10`, where the defaults'
/// changed workflow has an end: its own runs, so the cancel is free there.
fn own_changed_workflow_with_cancel_on_the_defaults_key(memory: &MemoryFile) {
    with_profile(memory);
    let own = press_end(&page_of(memory, &profile_scope()));
    change(memory, &profile_scope(), end_on(&own, "ctrl+f11")).unwrap();
    let end = press_end(&page_of(memory, &Scope::Defaults));
    change(memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    assert!(page_of(memory, &profile_scope()).changed);
    crate::settings::update(memory, |settings| {
        cancel_on(settings, &profile_scope(), "ctrl+f10")
    })
    .unwrap();
}

#[test]
fn a_change_of_the_defaults_lists_or_mode_beside_a_profile_with_its_own_changed_workflow_goes() {
    let mut refused = Vec::new();
    for field in ["end_keys", "post_process_mode"] {
        let memory = fresh();
        own_changed_workflow_with_cancel_on_the_defaults_key(&memory);
        let changed = crate::settings::update(&memory, |settings| {
            let defaults = crate::profiles::default_values(settings);
            let value = match field {
                "end_keys" => {
                    let mut ends = defaults.end_keys;
                    let mut more = ends[0].clone();
                    more.id = "end_1795307930099".to_string();
                    more.shortcut = "f8".to_string();
                    ends.push(more);
                    serde_json::to_value(ends).unwrap()
                }
                _ => {
                    let mode =
                        if defaults.post_process_mode == crate::settings::PostProcessMode::Never {
                            crate::settings::PostProcessMode::WithInstructionKey
                        } else {
                            crate::settings::PostProcessMode::Never
                        };
                    serde_json::to_value(mode).unwrap()
                }
            };
            crate::profile_layers::set_value(settings, &Scope::Defaults, field, value)
        });
        if let Err(code) = changed {
            refused.push(format!("{field}: {code}"));
            continue;
        }
        // Its own workflow stays, without an exit on its cancel.
        let page = page_of(&memory, &profile_scope());
        assert!(page.changed, "{field}");
        assert!(
            !page
                .exits
                .iter()
                .any(|exit| exit.keys.as_deref() == Some("ctrl+f10")),
            "{field}: the profile runs an exit on ctrl+f10"
        );
    }
    assert!(refused.is_empty(), "{refused:?}");
}

/// A profile's file whose lists are the defaults' here and whose cancel
/// lies on `keys`, imported through the way of the window's command.
fn import_with_cancel_on(
    app: &crate::fake_app::FakeApp,
    keys: &str,
) -> Result<crate::profile_transfer::ImportResult, crate::profile_transfer::TransferError> {
    let mut from = crate::settings::load(&app.file);
    let mut defaults = from.default_values.clone().unwrap();
    defaults.bindings.get_mut("cancel").unwrap().current_binding = keys.to_string();
    defaults.apply_to(&mut from);
    from.default_values = Some(defaults);
    let text = crate::profile_transfer::export_text(&from, DEFAULT_PROFILE_ID, None).unwrap();
    crate::profile_transfer::import_stored(
        app,
        &text,
        None,
        crate::profile_transfer::KeyConflictChoice::Keep,
        &crate::profile_import_trust::ImportConsent::default(),
        1_795_300_000_002,
    )
}

#[test]
fn an_imported_profile_with_its_cancel_on_a_key_of_the_workflow_it_would_follow_is_refused() {
    let app = crate::fake_app::FakeApp::default();
    let _ = crate::settings::load(&app.file);
    let end = press_end(&page_of(&app.file, &Scope::Defaults));
    change(&app.file, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    let before = app.file.stored();
    let refused = import_with_cancel_on(&app, "ctrl+f10")
        .map(|result| result.profile.map(|profile| profile.values.bindings))
        .expect_err("refused");
    assert_eq!(
        refused.code,
        crate::profile_transfer::TransferErrorCode::WorkflowKey
    );
    assert!(
        refused
            .detail
            .as_deref()
            .is_some_and(|detail| detail.starts_with("conflict:workflow:")),
        "{refused:?}"
    );
    assert_eq!(app.file.stored(), before, "nothing is stored");
    // With its cancel on a free key it comes in and follows the defaults'.
    let imported = import_with_cancel_on(&app, "ctrl+f11")
        .expect("imported")
        .profile
        .unwrap();
    assert_eq!(
        imported.values.bindings["cancel"].current_binding,
        "ctrl+f11"
    );
    let page = page_of(
        &app.file,
        &Scope::Profile {
            id: imported.id.clone(),
        },
    );
    assert!(page
        .exits
        .iter()
        .any(|exit| exit.keys.as_deref() == Some("ctrl+f10")));
}

/// A profile's file with an end key of its own (so it runs its own
/// workflow, made from its lists) and its cancel on `keys`, imported
/// through the way of the window's command.
fn import_with_own_end_and_cancel_on(
    app: &crate::fake_app::FakeApp,
    keys: &str,
) -> Result<crate::profile_transfer::ImportResult, crate::profile_transfer::TransferError> {
    let mut from = crate::settings::load(&app.file);
    let defaults = from.default_values.clone().unwrap();
    let mut end = defaults.end_keys[0].clone();
    end.id = "end_1795300000099".to_string();
    end.shortcut = "ctrl+f12".to_string();
    let mut cancel = defaults.bindings["cancel"].clone();
    cancel.current_binding = keys.to_string();
    from.profiles.push(crate::profiles::Profile::new(
        PROFILE,
        "Own ends",
        defaults.clone(),
    ));
    crate::profile_layers::set_entry(
        &mut from,
        &profile_scope(),
        "end_keys",
        &end.id,
        serde_json::to_value(&end).unwrap(),
    )
    .unwrap();
    crate::profile_layers::set_entry(
        &mut from,
        &profile_scope(),
        "bindings",
        "cancel",
        serde_json::to_value(cancel).unwrap(),
    )
    .unwrap();
    let text = crate::profile_transfer::export_text(&from, PROFILE, None).unwrap();
    crate::profile_transfer::import_stored(
        app,
        &text,
        None,
        crate::profile_transfer::KeyConflictChoice::Keep,
        &crate::profile_import_trust::ImportConsent::default(),
        1_795_300_000_002,
    )
}

#[test]
fn an_imported_profile_with_its_own_end_keys_is_not_refused_for_a_key_of_a_workflow_it_would_not_follow(
) {
    let app = crate::fake_app::FakeApp::default();
    let _ = crate::settings::load(&app.file);
    let end = press_end(&page_of(&app.file, &Scope::Defaults));
    change(&app.file, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    let imported = import_with_own_end_and_cancel_on(&app, "ctrl+f10")
        .expect("it runs its own workflow, which has no exit on ctrl+f10")
        .profile
        .unwrap();
    assert_eq!(
        imported.values.bindings["cancel"].current_binding,
        "ctrl+f10"
    );
}
