//! Changing a layer's workflow (W10): stored at once through
//! `settings::update`, the lists written along where they can say it, the
//! stored workflow that differs from them running, the starting picture,
//! and the reviews' hints of W9.

use super::*;
use crate::profile_layers::Scope;
use crate::workflow::edit::{Edit, Refused, Target, Told};
use crate::workflow::{On, Origin, REST};

const WORK: &str = "profile_1795300000001";
const NEVER: &str = "profile_1795300000002";
const FOLLOWS: &str = "profile_1795300000003";

fn platform() -> KeyPlatform {
    crate::settings::system_platform()
}

/// The exit of layer `id` that ends a recording running on with a press.
fn press_end(settings: &AppSettings, id: &str) -> crate::workflow::Exit {
    workflow_of(&layer(settings, id))
        .exits
        .into_iter()
        .find(|exit| {
            exit.on == On::Press
                && exit.from != REST
                && exit.to == REST
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
        })
        .unwrap()
}

/// The combination a start shortcut of layer `id` starts with at rest.
fn start_combo(settings: &AppSettings, id: &str) -> String {
    workflow_of(&layer(settings, id))
        .exits
        .into_iter()
        .find(|exit| {
            exit.from == REST
                && exit.on == On::Press
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StartRecording)
        })
        .unwrap()
        .keys
        .unwrap()
}

/// What layer `id`'s stored workflow notes of what it was made from.
fn note(settings: &AppSettings, id: &str) -> FromLists {
    from_lists_of(layer(settings, id).workflow.as_ref().unwrap()).unwrap()
}

fn what_runs(settings: &AppSettings, id: &str) -> (Made, Source) {
    runs(
        &layer(settings, id),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    )
}

/// The defaults' press end on F5, and a hold time of their own.
fn edited_defaults() -> (AppSettings, crate::workflow::Exit) {
    let mut settings = three_profiles();
    let end = press_end(&settings, DEFAULT_PROFILE_ID);
    let told = edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several {
            edits: vec![
                Edit::SetEvent {
                    exit: end.id.clone(),
                    on: On::Press,
                    keys: Some("f5".to_string()),
                },
                Edit::SetHoldMs { ms: 700 },
            ],
        },
        platform(),
    )
    .unwrap();
    assert_eq!(told, Told::Changed);
    (settings, end)
}

// ---- 2: a stored workflow that differs from the lists runs ------------------

#[test]
fn a_stored_workflow_the_lists_cant_say_runs_with_the_entries_its_exits_stand_for() {
    let (settings, end) = edited_defaults();
    let lists = from_lists(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    assert!(!note(&settings, DEFAULT_PROFILE_ID).lossless);
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    assert_ne!(made.workflow, lists.workflow);
    assert_eq!(made.workflow.hold_ms, 700);
    let now = made
        .workflow
        .exits
        .iter()
        .find(|exit| exit.id == end.id)
        .unwrap();
    assert_eq!(now.keys.as_deref(), Some("f5"));
    assert_eq!(made.origins.get(&end.id), lists.origins.get(&end.id));
    // The profile that follows the defaults runs theirs.
    let (follows, source) = what_runs(&settings, FOLLOWS);
    assert_eq!(source, Source::Stored);
    assert_eq!(follows.workflow, made.workflow);
    // And the kept workflow the keys look up is it.
    let kept = crate::workflow::make(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    assert!(kept.runs);
    assert_eq!(kept.made.workflow, made.workflow);
}

#[test]
fn a_stored_workflow_with_an_error_or_an_exit_that_stands_for_nothing_doesnt_run() {
    let (mut settings, end) = edited_defaults();
    let defaults = settings.default_values.as_mut().unwrap();
    let mut workflow = Workflow::from_json(defaults.workflow.as_ref().unwrap()).unwrap();
    let sha = from_lists_of(defaults.workflow.as_ref().unwrap())
        .unwrap()
        .sha256;
    // An exit added by hand that ends and stands for no entry.
    let mut added = workflow
        .exits
        .iter()
        .find(|exit| exit.id == end.id)
        .unwrap()
        .clone();
    added.id = "w9".to_string();
    added.keys = Some("f9".to_string());
    workflow.exits.push(added);
    defaults.workflow = Some(stored_form(&workflow, &sha, false));
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Lists);
    // One with an error.
    let defaults = settings.default_values.as_mut().unwrap();
    workflow.exits.pop();
    workflow.exits[0].steps.push(Step::type_text("!"));
    defaults.workflow = Some(stored_form(&workflow, &sha, false));
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Lists);
}

#[test]
fn a_lossless_workflow_this_build_makes_otherwise_is_made_anew_and_doesnt_run() {
    // Review of W9.
    let mut settings = three_profiles();
    let defaults = settings.default_values.as_mut().unwrap();
    let stored = defaults.workflow.clone().unwrap();
    let mut workflow = Workflow::from_json(&stored).unwrap();
    workflow.hold_ms += 1;
    let sha = from_lists_of(&stored).unwrap().sha256;
    defaults.workflow = Some(stored_form(&body(&workflow), &sha, true));
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Lists);
    let settled = settle(&mut settings, platform(), None);
    assert!(settled.changed);
    assert_eq!(
        body(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID))),
        made(&settings, &layer(&settings, DEFAULT_PROFILE_ID), platform())
    );
}

// ---- 3: saving ---------------------------------------------------------------

#[test]
fn a_change_goes_through_update_at_once_and_the_next_read_keeps_it() {
    let memory = MemoryFile::holding(json!({}));
    let _ = crate::settings::load(&memory);
    let before = crate::settings::load(&memory);
    let end = press_end(&before, DEFAULT_PROFILE_ID);
    crate::settings::update(&memory, |settings| {
        edit_layer(
            settings,
            DEFAULT_PROFILE_ID,
            &Edit::SetEvent {
                exit: end.id.clone(),
                on: On::Press,
                keys: Some("f5".to_string()),
            },
            platform(),
        )
        .map(|_| ())
        .map_err(|refused| refused.code)
    })
    .unwrap();
    let after = crate::settings::load(&memory);
    let workflow = workflow_of(&layer(&after, DEFAULT_PROFILE_ID));
    let now = workflow
        .exits
        .iter()
        .find(|exit| exit.id == end.id)
        .unwrap();
    assert_eq!(now.keys.as_deref(), Some("f5"));
    // The flat copy is what applies, and workflows.json keeps it too.
    assert_eq!(after.workflow, layer(&after, DEFAULT_PROFILE_ID).workflow);
    let kept = memory.kept().unwrap();
    assert_eq!(
        Some(&kept["layers"][DEFAULT_PROFILE_ID]["workflow"]),
        layer(&after, DEFAULT_PROFILE_ID).workflow.as_ref()
    );
}

#[test]
fn a_refused_change_stores_nothing() {
    let memory = MemoryFile::holding(json!({}));
    let before = crate::settings::load(&memory);
    let writes = memory.writes();
    let refused = crate::settings::update(&memory, |settings| {
        edit_layer(
            settings,
            DEFAULT_PROFILE_ID,
            &Edit::SetHoldMs { ms: 20 },
            platform(),
        )
        .map(|_| ())
        .map_err(|refused| refused.code)
    })
    .unwrap_err();
    assert_eq!(refused, "hold-time-out-of-range:50-3000");
    assert_eq!(memory.writes(), writes);
    assert_eq!(
        serde_json::to_value(crate::settings::load(&memory)).unwrap(),
        serde_json::to_value(before).unwrap()
    );
}

#[test]
fn a_key_renamed_is_written_along_into_the_lists_which_say_all_of_it() {
    let mut settings = three_profiles();
    let combo = start_combo(&settings, DEFAULT_PROFILE_ID);
    // The same main key with other modifiers: the lists make the same
    // ways (another main key would let both keys be down at once, which
    // the lists make more of, and is stored as the person drew it).
    let renamed = ["ctrl+command+space", "alt+command+space"]
        .into_iter()
        .find(|other| !crate::key_sides::identical_press(other, &combo))
        .unwrap();
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::RenameKey {
            from: combo.clone(),
            to: renamed.to_string(),
        },
        platform(),
    )
    .unwrap();
    let defaults = layer(&settings, DEFAULT_PROFILE_ID);
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert_eq!(
        body(&workflow_of(&defaults)),
        made(&settings, &defaults, platform())
    );
    let lists = serde_json::to_string(&(
        &defaults.start_keys,
        &defaults.hold_keys,
        &defaults.end_keys,
        &defaults.instruction_keys,
    ))
    .unwrap();
    assert!(lists.contains(renamed), "{lists}");
    assert!(
        !lists.contains(&format!("\"{combo}\"")),
        "{combo} left in {lists}"
    );
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Stored);
    // The profile that follows follows the lists too.
    assert_eq!(layer(&settings, FOLLOWS).workflow, defaults.workflow);
}

#[test]
fn an_end_removed_is_written_along_where_the_lists_can_say_it() {
    // A profile with a second end, F6, which it removes again.
    let mut settings = three_profiles();
    let mut values = layer(&settings, DEFAULT_PROFILE_ID);
    let mut second = values.end_keys[0].clone();
    second.id = "end_1795307930035".to_string();
    second.shortcut = "f6".to_string();
    values.end_keys.push(second);
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&values.end_keys).unwrap(),
    )
    .unwrap();
    settle(&mut settings, platform(), None);
    let workflow = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
    let f6: Vec<String> = workflow
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some("f6"))
        .map(|exit| exit.id.clone())
        .collect();
    assert!(!f6.is_empty());
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several {
            edits: f6
                .into_iter()
                .map(|exit| Edit::RemoveExit { exit })
                .collect(),
        },
        platform(),
    )
    .unwrap();
    let defaults = layer(&settings, DEFAULT_PROFILE_ID);
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert!(defaults
        .end_keys
        .iter()
        .all(|end| end.id != "end_1795307930035"));
}

#[test]
fn a_change_in_a_profile_that_follows_makes_the_workflow_its_own_and_leaves_the_defaults() {
    let mut settings = three_profiles();
    let defaults_before = layer(&settings, DEFAULT_PROFILE_ID).workflow;
    edit_layer(
        &mut settings,
        FOLLOWS,
        &Edit::SetHoldMs { ms: 900 },
        platform(),
    )
    .unwrap();
    let profile = settings
        .profiles
        .iter()
        .find(|profile| profile.id == FOLLOWS)
        .unwrap();
    assert!(profile.own.contains(FIELD));
    assert_eq!(workflow_of(&layer(&settings, FOLLOWS)).hold_ms, 900);
    assert_eq!(
        layer(&settings, DEFAULT_PROFILE_ID).workflow,
        defaults_before
    );
    assert_eq!(what_runs(&settings, FOLLOWS).0.workflow.hold_ms, 900);
}

#[test]
fn a_layer_that_isnt_there_or_a_workflow_that_cant_run_is_not_changed() {
    let mut settings = three_profiles();
    let refused = edit_layer(
        &mut settings,
        "profile_gone",
        &Edit::SetHoldMs { ms: 900 },
        platform(),
    )
    .unwrap_err();
    assert_eq!(
        refused,
        Refused {
            code: "layer-not-found:profile_gone".to_string()
        }
    );
    settings.default_values.as_mut().unwrap().workflow = Some(json!({ "format": 99, "exits": [] }));
    let refused = edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetHoldMs { ms: 900 },
        platform(),
    )
    .unwrap_err();
    assert_eq!(refused.code, "not-editable");
}

#[test]
fn undo_puts_the_workflow_before_back_and_the_lists_with_it() {
    let mut settings = three_profiles();
    let before = layer(&settings, DEFAULT_PROFILE_ID);
    let earlier = body(&workflow_of(&before));
    let combo = start_combo(&settings, DEFAULT_PROFILE_ID);
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::RenameKey {
            from: combo.clone(),
            to: "ctrl+shift+f2".to_string(),
        },
        platform(),
    )
    .unwrap();
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Replace {
            workflow: earlier.to_json(),
        },
        platform(),
    )
    .unwrap();
    let after = layer(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(after.start_keys, before.start_keys);
    assert_eq!(after.hold_keys, before.hold_keys);
    assert_eq!(after.end_keys, before.end_keys);
    assert_eq!(after.workflow, before.workflow);
}

#[test]
fn the_starting_picture_is_the_defaults_in_a_profile_and_the_factorys_in_the_defaults() {
    let mut settings = three_profiles();
    let factory = settings.default_values.clone().unwrap();
    // Each layer changed: the defaults' hold time, a key of the profile
    // with its own end.
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetHoldMs { ms: 900 },
        platform(),
    )
    .unwrap();
    let end = press_end(&settings, WORK);
    edit_layer(
        &mut settings,
        WORK,
        &Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
        platform(),
    )
    .unwrap();
    start_over(&mut settings, WORK, &factory, platform()).unwrap();
    let profile = settings
        .profiles
        .iter()
        .find(|profile| profile.id == WORK)
        .unwrap();
    assert!(!profile.own.contains(FIELD));
    assert!(profile
        .own_entries
        .values()
        .all(|entries| entries.own.is_empty()));
    assert_eq!(
        layer(&settings, WORK).workflow,
        layer(&settings, DEFAULT_PROFILE_ID).workflow
    );
    start_over(&mut settings, DEFAULT_PROFILE_ID, &factory, platform()).unwrap();
    let defaults = layer(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(defaults.end_keys, factory.end_keys);
    assert_eq!(defaults.workflow, factory.workflow);
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
}

// ---- The reviews' hints of W9 ----------------------------------------------------

#[test]
fn two_profiles_of_one_id_get_their_own_workflows_back() {
    // Review of W9.
    let mut stored = file("0.12.0");
    let first = stored["profiles"][0].clone();
    let mut second = first.clone();
    second["values"][FIELD] = json!({ "format": 1, "hold_ms": 777, "exits": [] });
    stored["profiles"] = json!([first, second]);
    let mut taken = stored.clone();
    let aside = Aside::take(&mut taken);
    let mut settings: AppSettings = serde_json::from_value(taken).unwrap();
    aside.put_back(&mut settings);
    assert_eq!(
        settings.profiles[0].values.workflow.as_ref(),
        Some(&stored["profiles"][0]["values"][FIELD])
    );
    assert_eq!(
        settings.profiles[1].values.workflow.as_ref(),
        Some(&stored["profiles"][1]["values"][FIELD])
    );
}

#[test]
fn a_profile_that_follows_is_exported_with_the_defaults_workflow() {
    // Review of W9.
    let (settings, _) = edited_defaults();
    let exported =
        crate::profile_transfer::profile_for_export(&settings, FOLLOWS, "Defaults").unwrap();
    assert_eq!(
        exported.values.workflow,
        layer(&settings, DEFAULT_PROFILE_ID).workflow
    );
}

#[test]
fn the_values_a_profile_applies_hold_the_workflow_it_follows() {
    // Review of W9.
    let (settings, _) = edited_defaults();
    let raw = settings
        .profiles
        .iter()
        .find(|profile| profile.id == FOLLOWS)
        .unwrap()
        .values
        .clone();
    assert_eq!(raw.workflow, None);
    let mut applied = settings.clone();
    applied.workflow = None;
    raw.apply_to(&mut applied);
    assert_eq!(
        applied.workflow,
        layer(&settings, DEFAULT_PROFILE_ID).workflow
    );
}

#[test]
fn an_origin_of_an_exit_of_the_lists_is_kept_by_its_id() {
    let (settings, end) = edited_defaults();
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert!(matches!(made.origins.get(&end.id), Some(Origin::Ends(_))));
    let _ = Target::New(0);
}

#[test]
fn an_imported_workflow_the_lists_dont_say_is_made_anew_from_them() {
    // Review of W9: a changed workflow runs now, so a file's
    // doesn't come along unasked.
    let mut settings = three_profiles();
    let end = press_end(&settings, WORK);
    edit_layer(
        &mut settings,
        WORK,
        &Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
        platform(),
    )
    .unwrap();
    assert!(!note(&settings, WORK).lossless);
    let text = crate::profile_transfer::build_export(&settings, WORK, "Defaults", None).unwrap();
    let (mut profile, key) = crate::profile_transfer::read_import(&text, None).unwrap();
    crate::profile_transfer::prepare_import_values(&text, &mut profile.values, &settings);
    // As the import stores it (`profile_transfer::import`).
    crate::profile_import_trust::settle(
        &mut profile.values,
        &crate::profiles::default_values(&settings),
        &Default::default(),
    );
    let result = crate::profile_transfer::apply_import(
        &mut settings,
        profile,
        key,
        crate::profile_transfer::KeyConflictChoice::Keep,
        "Defaults",
        1_795_400_000_000,
    );
    let id = result.profile.unwrap().id;
    let _ = settle(&mut settings, platform(), None);
    let imported = layer(&settings, &id);
    assert!(note(&settings, &id).lossless);
    assert_eq!(
        body(&workflow_of(&imported)),
        made(&settings, &imported, platform())
    );
}

#[test]
fn a_changed_workflow_of_a_layer_the_settings_lost_stays_beside_them() {
    // Review of W9.
    let mut settings = three_profiles();
    let end = press_end(&settings, WORK);
    edit_layer(
        &mut settings,
        WORK,
        &Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
        platform(),
    )
    .unwrap();
    let kept = settle(&mut settings, platform(), None).kept;
    let changed = kept.layers[WORK].clone();
    // The settings start anew from the factory's (a file set aside).
    let mut fresh = crate::settings::loaded_for(&facts(platform()), json!({}));
    let settled = settle(&mut fresh, platform(), Some(&kept));
    assert_eq!(settled.kept.layers.get(WORK), Some(&changed));
    // A layer that only followed its lists isn't kept for nothing.
    assert!(!settled.kept.layers.contains_key(NEVER));
}
