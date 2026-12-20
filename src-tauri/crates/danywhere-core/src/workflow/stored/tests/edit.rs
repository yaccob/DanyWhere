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
    .unwrap()
    .told;
    assert_eq!(told, Told::Changed);
    settle(&mut settings, platform(), None);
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

#[test]
fn a_stale_lossless_workflow_in_the_file_is_made_anew_by_the_read_before_a_change() {
    let mut settings = three_profiles();
    let defaults = settings.default_values.as_mut().unwrap();
    let stored = defaults.workflow.clone().unwrap();
    let mut workflow = Workflow::from_json(&stored).unwrap();
    workflow.hold_ms += 1;
    let sha = from_lists_of(&stored).unwrap().sha256;
    let stale = stored_form(&body(&workflow), &sha, true);
    defaults.workflow = Some(stale.clone());
    // A change this build made compares nothing it noted lossless …
    let mut after_change = settings.clone();
    settle_after_change(&mut after_change, platform(), None);
    assert_eq!(
        layer(&after_change, DEFAULT_PROFILE_ID).workflow,
        Some(stale.clone())
    );
    // … since every change reads the file first, which does.
    let memory = MemoryFile::holding(serde_json::to_value(&settings).unwrap());
    crate::settings::update(&memory, |_| Ok(())).unwrap();
    let again = crate::settings::load(&memory);
    assert_eq!(
        body(&workflow_of(&layer(&again, DEFAULT_PROFILE_ID))),
        made(&again, &layer(&again, DEFAULT_PROFILE_ID), platform())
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
            entries: vec![],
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

/// Imports profile `WORK` of `settings`, exported, into the settings
/// `memory` holds, as `profile_transfer::import` does, through
/// `settings::update`; the new profile's id. `change` changes the file's
/// values before.
fn imported_through_update(
    memory: &MemoryFile,
    change: impl FnOnce(&mut ProfileValues, &AppSettings),
) -> String {
    let settings = crate::settings::load(memory);
    let text = crate::profile_transfer::build_export(&settings, WORK, "Defaults", None).unwrap();
    let (mut profile, key) = crate::profile_transfer::read_import(&text, None).unwrap();
    crate::profile_transfer::prepare_import_values(&text, &mut profile.values, &settings);
    change(&mut profile.values, &settings);
    crate::profile_import_trust::settle(
        &mut profile.values,
        &crate::profiles::default_values(&settings),
        &Default::default(),
    );
    let mut id = String::new();
    crate::settings::update(memory, |settings| {
        let result = crate::profile_transfer::apply_import(
            settings,
            profile,
            key,
            crate::profile_transfer::KeyConflictChoice::Keep,
            "Defaults",
            1_795_400_000_000,
        );
        id = result.profile.unwrap().id;
        Ok(())
    })
    .unwrap();
    id
}

#[test]
fn an_imported_changed_workflow_is_kept_to_restore_and_offered_never_run() {
    let (memory, own) = work_changed();
    let id = imported_through_update(&memory, |_, _| {});
    let settings = crate::settings::load(&memory);
    // What runs is what its lists make here …
    assert!(note(&settings, &id).lossless);
    let imported = layer(&settings, &id);
    assert_eq!(
        body(&workflow_of(&imported)),
        made(&settings, &imported, platform())
    );
    // … and the file's is kept to restore, which the core offers.
    let kept = kept_of(&memory);
    let earlier = kept.layers[&id].earlier.as_ref().expect("kept to restore");
    assert_eq!(
        bare(&Workflow::from_json(&earlier.workflow).unwrap()),
        bare(&Workflow::from_json(&own).unwrap())
    );
    assert!(to_offer(&kept).contains(&id));
}

#[test]
fn an_imported_workflow_noted_lossless_that_its_lists_dont_make_is_made_anew() {
    let (memory, _) = work_changed();
    let id = imported_through_update(&memory, |values, settings| {
        // A file whose workflow says lossless, noted as made from these
        // very lists here, with keys nobody here chose.
        values.workflow = None;
        let mut made = from_lists(
            values,
            settings.hold_threshold_ms,
            platform(),
            settings.keyboard_implementation,
        );
        let sha = checksum(
            values,
            settings.hold_threshold_ms,
            platform(),
            settings.keyboard_implementation,
        );
        made.workflow.hold_ms += 1;
        values.workflow = Some(stored_form(&made.workflow, &sha, true));
    });
    let settings = crate::settings::load(&memory);
    let imported = layer(&settings, &id);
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

// ---- the end runs with the steps of the exit as changed ----------------------

/// A dictation that ends with `end` in layer `id`'s profile (`None`: the
/// one in use), as `dictation_snapshot::build` reads it.
fn ended(
    settings: &AppSettings,
    id: Option<&str>,
    end: &crate::end_keys::EndChoice,
) -> crate::dictation_snapshot::DictationSnapshot {
    crate::dictation_snapshot::build(crate::dictation_snapshot::SnapshotInputs {
        stored: settings,
        own_profile: id.map(|id| crate::app_profiles::DictationProfile {
            id: id.to_string(),
            values: crate::profiles::values_of(settings, id).unwrap(),
        }),
        end,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    })
}

#[test]
fn a_dictation_s_end_runs_with_the_values_of_its_exit_s_steps_as_changed() {
    use crate::workflow::tests::step_values::{other_than, value_of};
    let mut settings = three_profiles();
    let end = press_end(&settings, DEFAULT_PROFILE_ID);
    let lists = from_lists(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let Some(Origin::Ends(choice)) = lists.origins.get(&end.id).cloned() else {
        panic!("the press end ends: {:?}", lists.origins.get(&end.id));
    };
    let starting = [
        Action::StartRecording,
        Action::StartSecret,
        Action::RevealRecording,
    ];
    let (name, index) = crate::workflow::PARAMETERS
        .iter()
        .find_map(|parameter| {
            end.steps
                .iter()
                .position(|step| {
                    parameter.actions.contains(&step.action) && !starting.contains(&step.action)
                })
                .map(|index| (parameter.name, index))
        })
        .expect("a value the end's steps run with");
    let base = layer(&settings, FOLLOWS);
    let before = ended(&settings, Some(FOLLOWS), &choice);
    assert_eq!(value_of(&before.values, name), value_of(&base, name));
    let own = other_than(&base, name);
    let mut steps = end.steps.clone();
    steps[index].values.insert(name.to_string(), own.clone());
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: end.id.clone(),
            steps,
        },
        platform(),
    )
    .unwrap();
    // The profile that follows the defaults ends with the value of the
    // step as changed.
    let after = ended(&settings, Some(FOLLOWS), &choice);
    assert_eq!(value_of(&after.values, name), own, "{name}");
    // A profile with a workflow of its own ends as before.
    let ends = ended(&settings, Some(WORK), &choice);
    assert_eq!(
        value_of(&ends.values, name),
        value_of(&layer(&settings, WORK), name),
        "{name}"
    );
}

/// Settings of macOS, whose instruction shortcut records a spoken
/// instruction (Linux's holds without one), with end `SECOND_END` on F6.
fn macos_with_second_end() -> AppSettings {
    let mac = KeyPlatform::Macos;
    let mut settings = crate::settings::loaded_for(&facts(mac), json!({}));
    settings.keyboard_implementation = KeyboardImplementation::factory_on(mac);
    // Every list at once: a start key names the factory's ends.
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.start_keys = crate::start_keys::factory_start_keys_on(mac);
    defaults.hold_keys = crate::start_keys::factory_hold_keys_on(mac);
    defaults.end_keys = crate::end_keys::factory_end_keys_on(mac);
    defaults.instruction_keys = crate::instruction_keys::factory_instruction_keys_on(mac);
    defaults.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    defaults.workflow = None;
    settle(&mut settings, mac, None);
    with_end_at_on(&mut settings, SECOND_END, "f6", 1, KeyPlatform::Macos);
    settings
}

/// The press exits of the defaults that stand for end `SECOND_END` on F6:
/// one out of a circle where the text is recorded, one out of a circle
/// where the spoken instruction is.
fn second_end_by_phase(settings: &AppSettings) -> (crate::workflow::Exit, crate::workflow::Exit) {
    use crate::workflow::checks::Phase;
    let lists = from_lists(
        &layer(settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    );
    let phases = crate::workflow::checks::phases_of(&lists.workflow);
    let second = Origin::Ends(crate::end_keys::EndChoice::Key(SECOND_END.to_string()));
    let of_phase = |phase: Phase| {
        lists
            .workflow
            .exits
            .iter()
            .find(|exit| {
                exit.on == On::Press
                    && lists.origins.get(&exit.id) == Some(&second)
                    && phases.get(&exit.from) == Some(&phase)
            })
            .cloned()
            .unwrap_or_else(|| panic!("an exit of the second end in {phase:?}"))
    };
    (of_phase(Phase::Text), of_phase(Phase::Instruction))
}

#[test]
fn an_end_after_an_instruction_may_drop_its_post_processing_but_not_take_a_text_recording_s() {
    let mut settings = macos_with_second_end();
    let (text, instruction) = second_end_by_phase(&settings);
    let actions = |exit: &crate::workflow::Exit| -> Vec<Action> {
        exit.steps.iter().map(|step| step.action.clone()).collect()
    };
    // The end doesn't post-process in a text recording, but after an
    // instruction it does.
    assert_ne!(actions(&text), actions(&instruction));
    // The post-processing of a text recording after an instruction, which
    // would leave the instruction out: refused.
    let before = serde_json::to_value(&settings).unwrap();
    let mut of_text = instruction.steps.clone();
    for step in &mut of_text {
        if step.action == Action::PostProcessWithInstruction {
            step.action = Action::PostProcess;
        }
    }
    let refused = edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: instruction.id.clone(),
            steps: of_text,
        },
        KeyPlatform::Macos,
    )
    .unwrap_err();
    // The checks find it first: that post-processing needs no instruction.
    assert!(
        refused.code == format!("post-process-place:{}", instruction.id)
            || refused.code.starts_with("breaks:"),
        "{refused:?}"
    );
    assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    // The text recording's steps, without post-processing: the end sends
    // no instruction to a language model, and the app carries that out.
    let edit = alike(
        &settings,
        DEFAULT_PROFILE_ID,
        KeyPlatform::Macos,
        &instruction.id,
        &text.steps,
    );
    edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, KeyPlatform::Macos).unwrap();
}

/// `steps` for layer `id`'s exit `exit` and every exit of the lists that
/// stands for the same end out of a circle of the same phase, in one
/// change: the dictation's end carries out one set of steps for them all
/// (`edit::carried_out`, `end-steps-differ`).
fn alike(
    settings: &AppSettings,
    id: &str,
    platform: KeyPlatform,
    exit: &str,
    steps: &[Step],
) -> Edit {
    let lists = from_lists(
        &layer(settings, id),
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    );
    let phases = crate::workflow::checks::phases_of(&lists.workflow);
    let of = |exit: &crate::workflow::Exit| (lists.origins.get(&exit.id), phases.get(&exit.from));
    let own = lists
        .workflow
        .exits
        .iter()
        .find(|other| other.id == exit)
        .expect("the exit");
    Edit::Several {
        edits: lists
            .workflow
            .exits
            .iter()
            .filter(|other| of(other) == of(own))
            .map(|other| Edit::SetSteps {
                exit: other.id.clone(),
                steps: steps.to_vec(),
            })
            .collect(),
    }
}

/// Every press exit of the defaults out of a text recording that stands
/// for end `SECOND_END` on F6, in the order of their circles: the lists
/// make one out of each circle where a text recording runs on.
fn second_end_in_text(settings: &AppSettings) -> Vec<crate::workflow::Exit> {
    use crate::workflow::checks::Phase;
    let lists = from_lists(
        &layer(settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    );
    let phases = crate::workflow::checks::phases_of(&lists.workflow);
    let second = Origin::Ends(crate::end_keys::EndChoice::Key(SECOND_END.to_string()));
    let mut exits: Vec<_> = lists
        .workflow
        .exits
        .iter()
        .filter(|exit| {
            lists.origins.get(&exit.id) == Some(&second)
                && phases.get(&exit.from) == Some(&Phase::Text)
        })
        .cloned()
        .collect();
    exits.sort_by_key(|exit| exit.from);
    exits
}

/// `steps` with post-processing right after the recognition and Enter
/// after the text.
fn post_processed_with_enter(steps: &[Step]) -> Vec<Step> {
    let mut steps = steps.to_vec();
    let recognized = steps
        .iter()
        .position(|step| step.action == Action::Recognize)
        .unwrap();
    steps.insert(recognized + 1, Step::of(Action::PostProcess));
    let inserted = steps
        .iter()
        .position(|step| step.action == Action::Insert)
        .unwrap();
    steps.insert(inserted + 1, Step::with_key(Action::SendKey, "Enter"));
    steps
}

#[test]
fn one_of_an_end_s_exits_in_a_phase_may_not_take_steps_its_siblings_dont() {
    // The run doesn't hand the dictation's end the exit it took: every
    // end through F6 in a text recording reads one set of steps. One of
    // its exits changed alone would promise steps the others don't, and
    // whichever was taken, the end would carry out the changed one's.
    let mut settings = macos_with_second_end();
    let exits = second_end_in_text(&settings);
    assert!(exits.len() >= 2, "{}", exits.len());
    let last = exits.last().unwrap();
    let before = serde_json::to_value(&settings).unwrap();
    let refused = edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: last.id.clone(),
            steps: post_processed_with_enter(&last.steps),
        },
        KeyPlatform::Macos,
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("end-steps-differ:{}", exits[0].id));
    assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    // All of them alike, in one change: stored, and every end through F6
    // carries those steps out.
    let steps = post_processed_with_enter(&last.steps);
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several {
            edits: exits
                .iter()
                .map(|exit| Edit::SetSteps {
                    exit: exit.id.clone(),
                    steps: post_processed_with_enter(&exit.steps),
                })
                .collect(),
        },
        KeyPlatform::Macos,
    )
    .unwrap();
    let carried = end_steps(
        &layer(&settings, DEFAULT_PROFILE_ID),
        &crate::end_keys::EndChoice::Key(SECOND_END.to_string()),
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    )
    .expect("the changed steps");
    assert_eq!(carried.steps, steps);
}

#[test]
fn a_stored_workflow_whose_end_s_exits_in_a_phase_differ_doesnt_run() {
    // As a file could hold it: one of F6's exits in a text recording
    // post-processes and presses Enter, the others don't.
    let mut settings = macos_with_second_end();
    let exits = second_end_in_text(&settings);
    assert!(exits.len() >= 2, "{}", exits.len());
    let values = layer(&settings, DEFAULT_PROFILE_ID);
    let lists = from_lists(
        &values,
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    );
    let mut changed = crate::workflow::edit::with_origins(&lists.workflow, &lists);
    let last = exits.last().unwrap();
    for exit in changed.exits.iter_mut().filter(|exit| exit.id == last.id) {
        exit.steps = post_processed_with_enter(&exit.steps);
    }
    assert_eq!(
        crate::workflow::edit::carried_out(&changed, &lists, false),
        Err(format!("end-steps-differ:{}", exits[0].id))
    );
    let sha256 = sha_of(&settings, &values, KeyPlatform::Macos);
    settings.default_values.as_mut().unwrap().workflow =
        Some(stored_form(&changed, &sha256, false));
    let (_, source) = runs(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    );
    assert_eq!(source, Source::Lists);
}

#[test]
fn an_end_s_values_changed_in_a_text_recording_dont_reach_the_same_end_after_an_instruction() {
    use crate::workflow::tests::step_values::other_than;
    let mut settings = macos_with_second_end();
    let (text, _) = second_end_by_phase(&settings);
    let starting = [
        Action::StartRecording,
        Action::StartSecret,
        Action::RevealRecording,
    ];
    let (name, index) = crate::workflow::PARAMETERS
        .iter()
        .find_map(|parameter| {
            text.steps
                .iter()
                .position(|step| {
                    parameter.actions.contains(&step.action) && !starting.contains(&step.action)
                })
                .map(|index| (parameter.name, index))
        })
        .expect("a value the end's steps run with");
    let base = layer(&settings, DEFAULT_PROFILE_ID);
    let own = other_than(&base, name);
    let mut steps = text.steps.clone();
    steps[index].values.insert(name.to_string(), own.clone());
    let edit = alike(
        &settings,
        DEFAULT_PROFILE_ID,
        KeyPlatform::Macos,
        &text.id,
        &steps,
    );
    edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, KeyPlatform::Macos).unwrap();
    let plain = crate::end_keys::EndChoice::Key(SECOND_END.to_string());
    let defaults = layer(&settings, DEFAULT_PROFILE_ID);
    let steps_of = |choice: &crate::end_keys::EndChoice| {
        end_steps(
            &defaults,
            choice,
            settings.hold_threshold_ms,
            KeyPlatform::Macos,
            settings.keyboard_implementation,
        )
    };
    let holds_own = |steps: Option<crate::end_steps::ExitSteps>| {
        steps.is_some_and(|steps| {
            steps
                .steps
                .iter()
                .any(|step| step.values.get(name) == Some(&own))
        })
    };
    assert!(holds_own(steps_of(&plain)), "{name}");
    // The same end after an instruction runs with the values its own exit
    // says, which nobody changed.
    assert!(
        !holds_own(steps_of(&plain.clone().with_instruction_key())),
        "{name}"
    );
}

#[test]
fn a_dictation_s_end_reads_the_steps_of_the_workflow_its_recording_kept() {
    // The defaults' end was changed before the recording began; while it
    // runs, the settings change that step back. The recording kept the
    // workflow it began with (`transcription_coordinator::follow`), and its
    // end reads that workflow's steps, not those stored since.
    use crate::workflow::tests::step_values::{other_than, value_of};
    let mut settings = three_profiles();
    let end = press_end(&settings, DEFAULT_PROFILE_ID);
    let lists = from_lists(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let Some(Origin::Ends(choice)) = lists.origins.get(&end.id).cloned() else {
        panic!("the press end ends");
    };
    let starting = [
        Action::StartRecording,
        Action::StartSecret,
        Action::RevealRecording,
    ];
    let (name, index) = crate::workflow::PARAMETERS
        .iter()
        .find_map(|parameter| {
            end.steps
                .iter()
                .position(|step| {
                    parameter.actions.contains(&step.action) && !starting.contains(&step.action)
                })
                .map(|index| (parameter.name, index))
        })
        .expect("a value the end's steps run with");
    let base = layer(&settings, FOLLOWS);
    let own = other_than(&base, name);
    let mut steps = end.steps.clone();
    steps[index].values.insert(name.to_string(), own.clone());
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: end.id.clone(),
            steps,
        },
        platform(),
    )
    .unwrap();
    let began = std::sync::Arc::new(crate::workflow::make(
        &layer(&settings, FOLLOWS),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    ));
    // During the recording: the step as it was.
    let exit_now = press_end(&settings, DEFAULT_PROFILE_ID);
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::SetSteps {
            exit: exit_now.id.clone(),
            steps: end.steps.clone(),
        },
        platform(),
    )
    .unwrap();
    let followed = crate::workflow::Followed {
        layer: FOLLOWS.to_string(),
        kept: began.clone(),
    };
    let inputs = |settings| crate::dictation_snapshot::SnapshotInputs {
        stored: settings,
        own_profile: Some(crate::app_profiles::DictationProfile {
            id: FOLLOWS.to_string(),
            values: crate::profiles::values_of(settings, FOLLOWS).unwrap(),
        }),
        end: &choice,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &crate::context_collection::NoCollection,
        recording_began_ms: 0,
    };
    let kept = crate::dictation_snapshot::build_followed(inputs(&settings), Some(&followed));
    assert_eq!(value_of(&kept.values, name), own, "{name}");
    // A workflow another layer's keys followed says nothing of this one.
    let other = crate::workflow::Followed {
        layer: WORK.to_string(),
        kept: began,
    };
    let now = crate::dictation_snapshot::build_followed(inputs(&settings), Some(&other));
    assert_eq!(value_of(&now.values, name), value_of(&base, name), "{name}");
}

// ---- a change that replaces a coupled profile's changed workflow -----------

/// Changes layer `id` of the settings `memory` holds by `edit`, as the
/// page does: through `settings::update`, which settles every layer with
/// the workflows kept beside the settings.
fn change_stored(memory: &MemoryFile, id: &str, edit: Edit) {
    crate::settings::update(memory, |settings| {
        edit_layer(settings, id, &edit, platform())
            .map(|_| ())
            .map_err(|refused| refused.code)
    })
    .unwrap();
}

/// The settings with the profile with its own end changed by a person
/// (its press end on F5), stored with its kept workflows; and that
/// profile's changed workflow as stored.
fn work_changed() -> (MemoryFile, Value) {
    let memory = MemoryFile::holding(serde_json::to_value(three_profiles_before()).unwrap());
    let settings = crate::settings::load(&memory);
    let end = press_end(&settings, WORK);
    change_stored(
        &memory,
        WORK,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    );
    let settings = crate::settings::load(&memory);
    assert!(!note(&settings, WORK).lossless);
    let own = layer(&settings, WORK).workflow.unwrap();
    (memory, own)
}

/// A rename of `combo` the lists can say: the same main key with other
/// modifiers (another main key lets both keys be down at once, which the
/// lists make more ways of).
fn renamed_on_its_main_key(combo: &str) -> String {
    ["ctrl+command+space", "alt+command+space"]
        .into_iter()
        .find(|other| !crate::key_sides::identical_press(other, combo))
        .unwrap()
        .to_string()
}

/// The workflows kept beside the settings `memory` holds.
fn kept_of(memory: &MemoryFile) -> Kept {
    Kept::read(&memory.kept().expect("workflows.json")).unwrap()
}

/// The workflow kept to restore for layer `id`.
fn earlier_of(memory: &MemoryFile, id: &str) -> Option<Value> {
    let kept = Kept::read(&memory.kept().expect("workflows.json")).unwrap();
    kept.layers
        .get(id)
        .and_then(|layer| layer.earlier.as_ref())
        .map(|earlier| earlier.workflow.clone())
}

#[test]
fn a_key_renamed_in_the_defaults_keeps_a_coupled_profile_s_changed_workflow_to_restore() {
    let (memory, own) = work_changed();
    let settings = crate::settings::load(&memory);
    let combo = start_combo(&settings, DEFAULT_PROFILE_ID);
    change_stored(
        &memory,
        DEFAULT_PROFILE_ID,
        Edit::RenameKey {
            from: combo.clone(),
            to: renamed_on_its_main_key(&combo),
        },
    );
    let settings = crate::settings::load(&memory);
    // The profile's start key follows the defaults' lists, so its changed
    // workflow was made for other lists and is replaced by theirs …
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert_eq!(
        start_combo(&settings, WORK),
        renamed_on_its_main_key(&combo)
    );
    assert!(note(&settings, WORK).lossless);
    // … and stays restorable.
    assert_eq!(earlier_of(&memory, WORK), Some(own));
}

#[test]
fn the_defaults_starting_picture_keeps_a_coupled_profile_s_changed_workflow_to_restore() {
    let factory = three_profiles_before().default_values.unwrap();
    let memory = MemoryFile::holding(serde_json::to_value(three_profiles_before()).unwrap());
    let settings = crate::settings::load(&memory);
    let combo = start_combo(&settings, DEFAULT_PROFILE_ID);
    change_stored(
        &memory,
        DEFAULT_PROFILE_ID,
        Edit::RenameKey {
            from: combo.clone(),
            to: renamed_on_its_main_key(&combo),
        },
    );
    let settings = crate::settings::load(&memory);
    let end = press_end(&settings, WORK);
    change_stored(
        &memory,
        WORK,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    );
    let own = layer(&crate::settings::load(&memory), WORK)
        .workflow
        .unwrap();
    crate::settings::update(&memory, |settings| {
        start_over(settings, DEFAULT_PROFILE_ID, &factory, platform()).map_err(|r| r.code)
    })
    .unwrap();
    let settings = crate::settings::load(&memory);
    assert_eq!(start_combo(&settings, WORK), combo);
    assert_eq!(earlier_of(&memory, WORK), Some(own));
}

// ---- an exit's entry stays its own, and undo brings a removed one back ------

const SECOND_END: &str = "end_1795307930035";

/// The defaults with an end of their own beside the factory's: `shortcut`
/// at `index` of their end shortcuts, appending `{Tab}` and named, so its
/// entry is told from any other; settled.
fn with_end_at(settings: &mut AppSettings, id: &str, shortcut: &str, index: usize) {
    with_end_at_on(settings, id, shortcut, index, platform());
}

fn with_end_at_on(
    settings: &mut AppSettings,
    id: &str,
    shortcut: &str,
    index: usize,
    platform: KeyPlatform,
) {
    let mut ends = layer(settings, DEFAULT_PROFILE_ID).end_keys;
    let mut end = ends[0].clone();
    end.id = id.to_string();
    end.name = format!("Own {shortcut}");
    end.shortcut = shortcut.to_string();
    end.append_text = "{Tab}".to_string();
    end.post_processes = !end.post_processes;
    ends.insert(index.min(ends.len()), end);
    crate::profile_layers::set_value(
        settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    settle(settings, platform, None);
}

/// The ids of the exits of layer `id` on `keys`.
fn exits_on(settings: &AppSettings, id: &str, keys: &str) -> Vec<String> {
    workflow_of(&layer(settings, id))
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some(keys))
        .map(|exit| exit.id.clone())
        .collect()
}

/// What the exits of layer `id` on `keys` stand for, as its workflow runs.
fn standing_for(settings: &AppSettings, id: &str, keys: &str) -> Vec<Origin> {
    let (made, source) = what_runs(settings, id);
    assert_eq!(source, Source::Stored);
    let mut origins: Vec<Origin> = made
        .workflow
        .exits
        .iter()
        .filter(|exit| exit.keys.as_deref() == Some(keys))
        .filter_map(|exit| made.origins.get(&exit.id).cloned())
        .collect();
    origins.dedup();
    origins
}

#[test]
fn undo_after_an_end_removed_brings_its_entry_back_with_everything() {
    let mut settings = three_profiles();
    with_end_at(&mut settings, SECOND_END, "f6", 1);
    let before = layer(&settings, DEFAULT_PROFILE_ID);
    let f6 = exits_on(&settings, DEFAULT_PROFILE_ID, "f6");
    assert!(!f6.is_empty());
    let removed = edit_layer(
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
    settle(&mut settings, platform(), None);
    assert!(layer(&settings, DEFAULT_PROFILE_ID)
        .end_keys
        .iter()
        .all(|end| end.id != SECOND_END));
    let undo = removed.undo.expect("an undo");
    let undone = edit_layer(&mut settings, DEFAULT_PROFILE_ID, &undo, platform()).unwrap();
    settle(&mut settings, platform(), None);
    assert_eq!(undone.told, Told::Changed);
    let after = layer(&settings, DEFAULT_PROFILE_ID);
    // The entry with its name, prompt, appended text and keys, in its place.
    assert_eq!(after.end_keys, before.end_keys);
    assert_eq!(after.workflow, before.workflow);
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
}

#[test]
fn an_exit_stands_for_its_entry_also_after_the_lists_changed_in_between() {
    // The press end on F5, a change the lists can't say.
    let (mut settings, end) = edited_defaults();
    let lists = from_lists(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let own = lists.origins.get(&end.id).cloned().unwrap();
    assert_eq!(
        standing_for(&settings, DEFAULT_PROFILE_ID, "f5"),
        std::slice::from_ref(&own)
    );
    let changed = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
    // The lists get an end before the others: every exit after it has
    // another number in what they make now.
    with_end_at(&mut settings, SECOND_END, "f9", 0);
    // Undo to the changed workflow: its F5 still ends as the press end.
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Replace {
            workflow: changed,
            entries: vec![],
        },
        platform(),
    )
    .unwrap();
    settle(&mut settings, platform(), None);
    assert_eq!(standing_for(&settings, DEFAULT_PROFILE_ID, "f5"), [own]);
}

#[test]
fn a_restored_workflow_stands_for_its_entries_also_after_the_lists_changed() {
    let (mut settings, end) = edited_defaults();
    let lists = from_lists(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let own = lists.origins.get(&end.id).cloned().unwrap();
    let mut kept = settle(&mut settings, platform(), None).kept;
    // A change of the lists replaces the changed workflow, which is kept.
    let mut ends = layer(&settings, DEFAULT_PROFILE_ID).end_keys;
    let mut first = ends[0].clone();
    first.id = SECOND_END.to_string();
    first.shortcut = "f9".to_string();
    ends.insert(0, first);
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    kept = settle(&mut settings, platform(), Some(&kept)).kept;
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert_eq!(to_offer(&kept), [DEFAULT_PROFILE_ID]);
    restore_earlier(&mut settings, &mut kept, DEFAULT_PROFILE_ID, platform()).unwrap();
    assert!(!note(&settings, DEFAULT_PROFILE_ID).lossless);
    assert_eq!(standing_for(&settings, DEFAULT_PROFILE_ID, "f5"), [own]);
}

#[test]
fn a_changed_workflow_stored_without_its_entries_is_made_anew_and_kept_to_restore() {
    // A changed workflow as the first part of W10 stored it: its exits
    // name no entries, and the lists' numbers may have moved since.
    let (mut settings, _) = edited_defaults();
    let mut changed = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
    changed
        .as_object_mut()
        .unwrap()
        .remove(crate::workflow::edit::STANDS_FOR);
    settings.default_values.as_mut().unwrap().workflow = Some(changed.clone());
    let kept = settle(&mut settings, platform(), None).kept;
    assert!(note(&settings, DEFAULT_PROFILE_ID).lossless);
    let defaults = layer(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(
        body(&workflow_of(&defaults)),
        made(&settings, &defaults, platform())
    );
    assert_eq!(
        kept.layers[DEFAULT_PROFILE_ID]
            .earlier
            .as_ref()
            .map(|earlier| &earlier.workflow),
        Some(&changed)
    );
}

/// [`edited_defaults`] with the changed workflow as the first part of W10
/// stored it, without the entries its exits stand for, made anew from the
/// lists and kept to restore.
fn earlier_without_entries() -> (AppSettings, Kept, crate::workflow::Exit) {
    let (mut settings, end) = edited_defaults();
    let mut changed = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
    changed
        .as_object_mut()
        .unwrap()
        .remove(crate::workflow::edit::STANDS_FOR);
    settings.default_values.as_mut().unwrap().workflow = Some(changed);
    let kept = settle(&mut settings, platform(), None).kept;
    assert!(kept.layers[DEFAULT_PROFILE_ID].earlier.is_some());
    (settings, kept, end)
}

#[test]
fn an_earlier_workflow_without_its_entries_is_restored_while_the_lists_are_as_it_was_made_from() {
    let (mut settings, mut kept, end) = earlier_without_entries();
    let lists = from_lists(
        &layer(&settings, DEFAULT_PROFILE_ID),
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let own = lists.origins.get(&end.id).cloned().unwrap();
    restore_earlier(&mut settings, &mut kept, DEFAULT_PROFILE_ID, platform()).unwrap();
    assert_eq!(standing_for(&settings, DEFAULT_PROFILE_ID, "f5"), [own]);
}

#[test]
fn an_earlier_workflow_without_its_entries_isnt_restored_once_the_lists_changed() {
    let (mut settings, kept, _) = earlier_without_entries();
    // The lists get an end before the others: every exit after it has
    // another number in what they make now, and the ids of the earlier
    // workflow's exits would stand for other entries.
    let mut ends = layer(&settings, DEFAULT_PROFILE_ID).end_keys;
    let mut end = ends[0].clone();
    end.id = SECOND_END.to_string();
    end.shortcut = "f9".to_string();
    end.append_text = "{Tab}".to_string();
    ends.insert(0, end);
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    let mut kept = settle(&mut settings, platform(), Some(&kept)).kept;
    assert!(kept.layers[DEFAULT_PROFILE_ID].earlier.is_some());
    let before = serde_json::to_value(&settings).unwrap();
    let refused =
        restore_earlier(&mut settings, &mut kept, DEFAULT_PROFILE_ID, platform()).unwrap_err();
    assert!(
        refused.starts_with("workflow-earlier-stands-for-nothing"),
        "{refused}"
    );
    assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    // Still kept, for a build or lists that can say what it stands for.
    assert!(kept.layers[DEFAULT_PROFILE_ID].earlier.is_some());
}

#[test]
fn a_changed_workflow_noting_an_entry_of_a_kind_this_build_doesnt_know_stays_and_doesnt_run() {
    let (mut settings, end) = edited_defaults();
    let mut newer = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
    newer[crate::workflow::edit::STANDS_FOR][&end.id] = json!({ "rings_a_bell": { "id": "x" } });
    settings.default_values.as_mut().unwrap().workflow = Some(newer.clone());
    let kept = settle(&mut settings, platform(), None).kept;
    // As a newer build wrote it, not made anew from the lists.
    assert_eq!(
        layer(&settings, DEFAULT_PROFILE_ID).workflow.as_ref(),
        Some(&newer)
    );
    assert!(kept.layers[DEFAULT_PROFILE_ID].earlier.is_none());
    // Its exit stands for nothing this build can carry out: the lists run.
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Lists);
}

#[test]
fn a_start_at_rest_noting_an_entry_of_a_kind_this_build_doesnt_know_doesnt_run_either() {
    let (mut settings, _) = edited_defaults();
    let start = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID))
        .exits
        .into_iter()
        .find(|exit| {
            exit.from == REST
                && exit.on == On::Press
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StartRecording)
        })
        .unwrap();
    let mut newer = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
    newer[crate::workflow::edit::STANDS_FOR][&start.id] = json!({ "rings_a_bell": { "id": "x" } });
    settings.default_values.as_mut().unwrap().workflow = Some(newer.clone());
    settle(&mut settings, platform(), None);
    assert_eq!(
        layer(&settings, DEFAULT_PROFILE_ID).workflow.as_ref(),
        Some(&newer)
    );
    // It would start under a binding of its own; it stands for what a
    // newer build noted, which this one can't carry out: the lists run.
    assert_eq!(what_runs(&settings, DEFAULT_PROFILE_ID).1, Source::Lists);
}

#[test]
fn undo_after_a_profile_s_own_end_removed_brings_it_back_as_its_own() {
    let mut settings = three_profiles();
    let mut ends = layer(&settings, WORK).end_keys;
    let mut own = ends[0].clone();
    own.id = SECOND_END.to_string();
    own.shortcut = "f6".to_string();
    own.append_text = "{Enter}".to_string();
    own.post_processes = !own.post_processes;
    ends.push(own);
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Profile {
            id: WORK.to_string(),
        },
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    settle(&mut settings, platform(), None);
    let profile_of = |settings: &AppSettings| {
        settings
            .profiles
            .iter()
            .find(|profile| profile.id == WORK)
            .unwrap()
            .clone()
    };
    let before = profile_of(&settings);
    assert!(before.own_entries["end_keys"].own.contains(SECOND_END));
    let f6 = exits_on(&settings, WORK, "f6");
    let removed = edit_layer(
        &mut settings,
        WORK,
        &Edit::Several {
            edits: f6
                .into_iter()
                .map(|exit| Edit::RemoveExit { exit })
                .collect(),
        },
        platform(),
    )
    .unwrap();
    settle(&mut settings, platform(), None);
    assert!(profile_of(&settings)
        .values
        .end_keys
        .iter()
        .all(|end| end.id != SECOND_END));
    edit_layer(&mut settings, WORK, &removed.undo.unwrap(), platform()).unwrap();
    settle(&mut settings, platform(), None);
    let after = profile_of(&settings);
    assert_eq!(after.values.end_keys, before.values.end_keys);
    assert_eq!(after.own_entries, before.own_entries);
    assert_eq!(after.values.workflow, before.values.workflow);
}

fn profile_of(settings: &AppSettings, id: &str) -> crate::profiles::Profile {
    settings
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .unwrap()
        .clone()
}

/// Removes every exit of layer `id` on `keys`, and gives back the undo.
fn remove_exits_on(settings: &mut AppSettings, id: &str, keys: &str) -> Edit {
    let exits = exits_on(settings, id, keys);
    assert!(!exits.is_empty());
    let removed = edit_layer(
        settings,
        id,
        &Edit::Several {
            edits: exits
                .into_iter()
                .map(|exit| Edit::RemoveExit { exit })
                .collect(),
        },
        platform(),
    )
    .unwrap();
    settle(settings, platform(), None);
    removed.undo.expect("an undo")
}

#[test]
fn undo_in_the_defaults_keeps_an_end_switched_off_where_a_profile_had_switched_it_off() {
    let mut settings = three_profiles();
    with_end_at(&mut settings, SECOND_END, "f6", 1);
    crate::profile_layers::remove_entry(
        &mut settings,
        &Scope::Profile {
            id: FOLLOWS.to_string(),
        },
        "end_keys",
        SECOND_END,
    )
    .unwrap();
    settle(&mut settings, platform(), None);
    let before = profile_of(&settings, FOLLOWS);
    assert!(before.own_entries["end_keys"].off.contains(SECOND_END));
    let undo = remove_exits_on(&mut settings, DEFAULT_PROFILE_ID, "f6");
    edit_layer(&mut settings, DEFAULT_PROFILE_ID, &undo, platform()).unwrap();
    settle(&mut settings, platform(), None);
    let after = profile_of(&settings, FOLLOWS);
    // Still switched off there, and so not one of its ends.
    assert_eq!(after.own_entries, before.own_entries);
    assert_eq!(after.values.end_keys, before.values.end_keys);
    assert_eq!(after.values.workflow, before.values.workflow);
    // The defaults have it back.
    assert!(layer(&settings, DEFAULT_PROFILE_ID)
        .end_keys
        .iter()
        .any(|end| end.id == SECOND_END));
}

#[test]
fn undo_in_a_profile_brings_an_entry_it_followed_back_as_followed() {
    let mut settings = three_profiles();
    with_end_at(&mut settings, SECOND_END, "f6", 1);
    let before = profile_of(&settings, FOLLOWS);
    assert!(before.own_entries.is_empty());
    assert!(!before.own.contains(FIELD));
    let undo = remove_exits_on(&mut settings, FOLLOWS, "f6");
    assert!(profile_of(&settings, FOLLOWS).own_entries["end_keys"]
        .off
        .contains(SECOND_END));
    edit_layer(&mut settings, FOLLOWS, &undo, platform()).unwrap();
    settle(&mut settings, platform(), None);
    let after = profile_of(&settings, FOLLOWS);
    assert_eq!(after.own_entries, before.own_entries);
    assert_eq!(after.own, before.own);
    assert_eq!(after.values.end_keys, before.values.end_keys);
    assert_eq!(
        after.values.workflow, None,
        "it follows the defaults' workflow again"
    );
    // Coupled: a change of the entry in the defaults reaches it.
    let mut ends = layer(&settings, DEFAULT_PROFILE_ID).end_keys;
    let second = ends.iter_mut().find(|end| end.id == SECOND_END).unwrap();
    second.append_text = "{Escape}".to_string();
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    let followed = profile_of(&settings, FOLLOWS);
    let second = followed
        .values
        .end_keys
        .iter()
        .find(|end| end.id == SECOND_END)
        .unwrap();
    assert_eq!(second.append_text, "{Escape}");
}

#[test]
fn entries_for_a_list_that_isnt_one_are_refused_and_nothing_changes() {
    let mut settings = three_profiles();
    let before = settings.clone();
    let workflow = layer(&settings, DEFAULT_PROFILE_ID).workflow.unwrap();
    let refused = edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Replace {
            workflow,
            entries: vec![crate::workflow::edit::ListEntry {
                list: "history".to_string(),
                index: 0,
                entry: json!({ "id": "x" }),
                followed: false,
                off_in: Vec::new(),
            }],
        },
        platform(),
    )
    .unwrap_err();
    assert_eq!(refused.code, "entries-not-back:list");
    assert_eq!(
        serde_json::to_value(&settings).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
}

// ---- an end's steps decide nothing the app doesn't carry out ----------------

/// An exit of layer `id` that ends a recording as an end shortcut does
/// and whose steps hold `action`, or lack it where `holds` is false.
fn end_exit_with(
    settings: &AppSettings,
    id: &str,
    action: Action,
    holds: bool,
) -> Option<crate::workflow::Exit> {
    let values = layer(settings, id);
    let lists = from_lists(
        &values,
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    lists.workflow.exits.into_iter().find(|exit| {
        matches!(lists.origins.get(&exit.id), Some(Origin::Ends(_)))
            && exit.steps.iter().any(|step| step.action == action) == holds
            && exit.steps.iter().any(|step| step.action == Action::Insert)
    })
}

/// Whether `step` takes the text somewhere or follows it there.
fn delivers(step: &Step) -> bool {
    matches!(
        step.action,
        Action::Insert | Action::Clipboard | Action::TypeText | Action::SendKey
    )
}

/// Layer `id`'s exit `exit` with `steps` instead: refused with the code
/// that the app doesn't carry them out, and nothing stored.
fn refused_steps(settings: &mut AppSettings, id: &str, exit: &str, steps: Vec<Step>) {
    refused_steps_with(settings, id, exit, steps, "steps-not-carried-out");
}

/// Layer `id`'s exit `exit`, and the exits of the same end in its phase
/// ([`alike`]), with `steps` instead: stored, the workflow that runs then
/// a person's with the exit's steps as given.
fn taken_steps(settings: &mut AppSettings, id: &str, exit: &str, steps: Vec<Step>) {
    let edit = alike(settings, id, platform(), exit, &steps);
    edit_layer(settings, id, &edit, platform()).unwrap();
    let (made, source) = what_runs(settings, id);
    assert_eq!(source, Source::Stored);
    let now = made
        .workflow
        .exits
        .iter()
        .find(|other| other.id == exit)
        .unwrap();
    assert_eq!(now.steps, steps);
}

/// [`refused_steps`] with the code `kind`.
fn refused_steps_with(
    settings: &mut AppSettings,
    id: &str,
    exit: &str,
    steps: Vec<Step>,
    kind: &str,
) {
    let before = serde_json::to_value(&*settings).unwrap();
    let refused = edit_layer(
        settings,
        id,
        &Edit::SetSteps {
            exit: exit.to_string(),
            steps,
        },
        platform(),
    )
    .unwrap_err();
    assert_eq!(refused.code, format!("{kind}:{exit}"));
    assert_eq!(serde_json::to_value(&*settings).unwrap(), before);
}

#[test]
fn an_end_s_post_processing_step_taken_away_or_added_runs_and_elsewhere_is_refused() {
    let settings = three_profiles();
    // The profile that always post-processes: its ends have the step.
    let always =
        if layer(&settings, NEVER).post_process_mode == crate::settings::PostProcessMode::Always {
            NEVER
        } else {
            DEFAULT_PROFILE_ID
        };
    let mut found = 0;
    for (id, holds) in [(always, true), (DEFAULT_PROFILE_ID, false), (WORK, false)] {
        let Some(exit) = end_exit_with(&settings, id, Action::PostProcess, holds) else {
            continue;
        };
        found += 1;
        let steps: Vec<Step> = if holds {
            exit.steps
                .iter()
                .filter(|step| step.action != Action::PostProcess)
                .cloned()
                .collect()
        } else {
            let mut steps = exit.steps.clone();
            let at = steps
                .iter()
                .position(|step| step.action == Action::Recognize)
                .unwrap();
            steps.insert(at + 1, Step::of(Action::PostProcess));
            steps
        };
        let mut changed = settings.clone();
        let never =
            layer(&settings, id).post_process_mode == crate::settings::PostProcessMode::Never;
        if never {
            // A profile that never post-processes sends nothing, whatever
            // an exit says: refused.
            assert!(!holds);
            refused_steps_with(&mut changed, id, &exit.id, steps, "post-process-never");
            continue;
        }
        taken_steps(&mut changed, id, &exit.id, steps);
        if !holds {
            // Right before the text goes in, after History: refused.
            let mut late = exit.steps.clone();
            let at = late
                .iter()
                .position(|step| step.action == Action::Insert)
                .unwrap();
            late.insert(at, Step::of(Action::PostProcess));
            let mut changed = settings.clone();
            refused_steps_with(&mut changed, id, &exit.id, late, "post-process-place");
        }
    }
    assert!(found >= 2, "{found}");
}

#[test]
fn an_end_s_delivery_changes_as_far_as_the_end_carries_it_out() {
    let settings = three_profiles();
    let exit = end_exit_with(&settings, WORK, Action::Insert, true).unwrap();
    // Kept in History only: nothing inserted, typed or pressed.
    let without: Vec<Step> = exit
        .steps
        .iter()
        .filter(|step| !delivers(step))
        .cloned()
        .collect();
    // Another key after the text.
    let mut other_key = exit.steps.clone();
    other_key.push(Step::with_key(Action::SendKey, "Tab"));
    // A text typed after it.
    let mut typed = exit.steps.clone();
    typed.push(Step::type_text("!"));
    for steps in [without, other_key, typed] {
        let mut changed = settings.clone();
        taken_steps(&mut changed, WORK, &exit.id, steps);
    }
    // Inserted before the entry is kept: refused.
    let mut early = exit.steps.clone();
    let at = early
        .iter()
        .position(|step| step.action == Action::Insert)
        .unwrap();
    let insert = early.remove(at);
    let history = early
        .iter()
        .position(|step| step.action == Action::History)
        .unwrap();
    early.insert(history, insert);
    let mut changed = settings.clone();
    refused_steps(&mut changed, WORK, &exit.id, early);
}

#[test]
fn a_stored_end_whose_steps_the_app_doesnt_carry_out_doesnt_run() {
    let mut settings = three_profiles();
    let exit = end_exit_with(&settings, WORK, Action::Insert, true).unwrap();
    // As a file could hold it: the same workflow with that end inserting
    // its text before the entry is kept, noting its entries.
    let values = layer(&settings, WORK);
    let lists = from_lists(
        &values,
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    );
    let mut changed = crate::workflow::edit::with_origins(&lists.workflow, &lists);
    for other in changed.exits.iter_mut().filter(|other| other.id == exit.id) {
        // The text inserted before its entry is kept.
        let at = other
            .steps
            .iter()
            .position(|step| step.action == Action::Insert)
            .unwrap();
        let insert = other.steps.remove(at);
        let history = other
            .steps
            .iter()
            .position(|step| step.action == Action::History)
            .unwrap();
        other.steps.insert(history, insert);
    }
    assert_eq!(
        crate::workflow::edit::carried_out(&changed, &lists, false),
        Err(format!("steps-not-carried-out:{}", exit.id))
    );
    let sha256 = sha_of(&settings, &values, platform());
    let profile = settings
        .profiles
        .iter_mut()
        .find(|profile| profile.id == WORK)
        .unwrap();
    profile.values.workflow = Some(stored_form(&changed, &sha256, false));
    assert_eq!(what_runs(&settings, WORK).1, Source::Lists);
}

// ---- keys only a changed workflow has ------------------------------------------

/// Layer `id`'s values with its start shortcut's combination renamed to
/// `keys` in every exit of its workflow, stored as a person's change (not
/// what the lists make), for `library`.
fn start_moved_to(
    settings: &AppSettings,
    id: &str,
    keys: &str,
    library: crate::settings::KeyboardImplementation,
) -> ProfileValues {
    let mut values = layer(settings, id);
    let hold = settings.hold_threshold_ms;
    let lists = from_lists(&values, hold, platform(), library);
    let old = lists
        .workflow
        .exits
        .iter()
        .find(|exit| {
            exit.from == REST
                && exit.on == On::Press
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StartRecording)
        })
        .and_then(|exit| exit.keys.clone())
        .unwrap();
    let mut moved = crate::workflow::edit::with_origins(&lists.workflow, &lists);
    for exit in moved.exits.iter_mut() {
        if exit.keys.as_deref() == Some(old.as_str()) {
            exit.keys = Some(keys.to_string());
        }
    }
    values.workflow = Some(stored_form(
        &moved,
        &checksum(&values, hold, platform(), library),
        false,
    ));
    values
}

#[test]
fn a_changed_workflow_with_a_key_its_library_doesnt_take_doesnt_run_and_its_lists_do() {
    // The backends register the lists' start shortcuts at their start,
    // each checked and reset where they can't take it
    // (`shortcut::backend::reset_invalid`); the first pass after it moves
    // a start to the key its workflow gives it. A key the library can't
    // take would leave the start without any key: such a workflow doesn't
    // run, and the lists' keys, which the start checked, stay.
    use crate::settings::KeyboardImplementation;
    let settings = three_profiles();
    let hold = settings.hold_threshold_ms;
    for (keys, library, runs_it) in [
        ("f10", KeyboardImplementation::Tauri, true),
        ("fn+f10", KeyboardImplementation::Tauri, false),
        ("fn+f10", KeyboardImplementation::HandyKeys, true),
    ] {
        let values = start_moved_to(&settings, DEFAULT_PROFILE_ID, keys, library);
        let (made, source) = runs(&values, hold, platform(), library);
        assert_eq!(source == Source::Stored, runs_it, "{keys} with {library:?}");
        if !runs_it {
            assert_eq!(
                made.workflow,
                from_lists(&values, hold, platform(), library).workflow
            );
        }
    }
}

#[test]
fn a_whole_app_shortcut_on_a_key_only_a_changed_workflow_has_is_refused() {
    // The check of the whole app's shortcuts (`app_keys::check`) reads the
    // keys of the lists; a start moved in a workflow the lists can't say
    // has keys of its own, which no app shortcut may take either.
    let mut settings = three_profiles();
    let values = start_moved_to(&settings, WORK, "f10", settings.keyboard_implementation);
    let profile = settings.profiles.iter_mut().find(|p| p.id == WORK).unwrap();
    profile.values.workflow = values.workflow;
    let id = crate::app_keys::APP_BINDINGS[0];
    let refused = crate::app_keys::check(&settings, id, "f10").unwrap_err();
    assert!(refused.starts_with("conflict:workflow:"), "{refused}");
    assert!(refused.ends_with(&format!("@{WORK}")), "{refused}");
    assert_eq!(crate::app_keys::check(&settings, id, "f11"), Ok(()));
}

#[test]
fn a_whole_app_shortcut_on_a_key_the_running_recording_s_workflow_kept_is_refused() {
    // A locked recording kept the workflow it began with; its start key
    // was moved to F11 since. Until rest F10 stays registered for it, so
    // no shortcut of the whole app may take F10 meanwhile.
    let mut settings = three_profiles();
    let platform = platform();
    let library = settings.keyboard_implementation;
    let mut began = layer(&settings, DEFAULT_PROFILE_ID);
    began.start_keys[0].shortcut = "f10".to_string();
    let followed = crate::workflow::Followed {
        layer: DEFAULT_PROFILE_ID.to_string(),
        kept: std::sync::Arc::new(crate::workflow::make(
            &began,
            settings.hold_threshold_ms,
            platform,
            library,
        )),
    };
    settings.default_values.as_mut().unwrap().start_keys[0].shortcut = "f11".to_string();
    let id = crate::app_keys::APP_BINDINGS[0];
    assert_eq!(crate::app_keys::check(&settings, id, "f10"), Ok(()));
    let refused = crate::app_keys::check_while(&settings, id, "f10", Some(&followed)).unwrap_err();
    assert!(refused.starts_with("conflict:workflow:"), "{refused}");
    assert!(
        refused.ends_with(&format!("@{DEFAULT_PROFILE_ID}")),
        "{refused}"
    );
    assert_eq!(
        crate::app_keys::check_while(&settings, id, "f12", Some(&followed)),
        Ok(())
    );
}

mod kept;
