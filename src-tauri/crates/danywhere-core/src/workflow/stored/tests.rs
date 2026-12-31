//! The stored workflow: where it is kept, the move from the lists at the
//! update, an older app and back, a value that doesn't read, what runs,
//! and profiles exported and imported (plan of the workflows, 2a, 2b, 2d).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::*;
use crate::settings::testing::MemoryFile;
use crate::settings::SystemFacts;
use crate::workflow::tests::switched_off;
use crate::workflow::{check, errors, Action, CheckContext, Problem, Step};

mod another_library;
mod damaged;
mod edit;
mod not_running;
mod older_file;
mod own_keys;
mod template;
pub(in crate::workflow) mod typed_meanwhile;

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];

fn facts(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// The facts of the three Linux sessions the old files' tests open them in,
/// and of macOS and Windows.
fn sessions() -> Vec<SystemFacts> {
    let linux = |layer_shell: bool, reads: bool| SystemFacts {
        platform: Some(KeyPlatform::Linux),
        overlay_layer_shell: layer_shell,
        selection_on_request: Some(reads),
        ..SystemFacts::default()
    };
    vec![
        linux(false, true),
        linux(true, true),
        linux(false, false),
        facts(KeyPlatform::Macos),
        facts(KeyPlatform::Windows),
    ]
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files")
}

/// Every kept settings file, by its version, as the settings it holds.
fn every_file() -> Vec<(String, Value)> {
    let mut files: Vec<(String, Value)> = std::fs::read_dir(folder())
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            let file = path.join("settings_store.json");
            file.is_file().then(|| {
                let text = std::fs::read_to_string(&file).unwrap();
                let stored: Value = serde_json::from_str(&text).unwrap();
                (
                    path.file_name().unwrap().to_string_lossy().to_string(),
                    stored["settings"].clone(),
                )
            })
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(files.len() >= 9, "only {} files", files.len());
    files
}

/// The settings file of `version`.
fn file(version: &str) -> Value {
    every_file()
        .into_iter()
        .find(|(name, _)| name == version)
        .unwrap()
        .1
}

/// `stored` as an older app writes it back: without a `workflow` anywhere.
fn without_workflows(mut stored: Value) -> Value {
    fn strip(value: &mut Value) {
        if let Some(map) = value.as_object_mut() {
            map.remove(FIELD);
        }
    }
    strip(&mut stored);
    strip(&mut stored["default_values"]);
    if let Some(profiles) = stored["profiles"].as_array_mut() {
        for profile in profiles {
            strip(&mut profile["values"]);
        }
    }
    stored
}

/// The layers of `settings`: the defaults' values, then each profile's,
/// each with the workflow it holds ([`of_layer`]: a profile that follows
/// the defaults holds theirs without a copy of its own).
fn layers(settings: &AppSettings) -> Vec<(String, ProfileValues)> {
    std::iter::once((
        DEFAULT_PROFILE_ID.to_string(),
        settings.default_values.clone().unwrap(),
    ))
    .chain(
        settings
            .profiles
            .iter()
            .map(|profile| (profile.id.clone(), profile.values.clone())),
    )
    .map(|(id, mut values)| {
        values.workflow = of_layer(settings, &id).cloned();
        (id, values)
    })
    .collect()
}

/// The layer `id` of `settings`.
fn layer(settings: &AppSettings, id: &str) -> ProfileValues {
    layers(settings)
        .into_iter()
        .find(|(layer, _)| layer == id)
        .unwrap()
        .1
}

fn workflow_of(values: &ProfileValues) -> Workflow {
    Workflow::from_json(values.workflow.as_ref().expect("a workflow")).unwrap()
}

/// The layers with a workflow the lists replaced, kept to bring back.
pub(in crate::workflow) fn replaced_in(kept: &Kept) -> Vec<&str> {
    kept.layers
        .iter()
        .filter(|(_, layer)| layer.earlier.is_some())
        .map(|(id, _)| id.as_str())
        .collect()
}

/// Brings back what is previous in layer `id`, as the page does.
pub(in crate::workflow) fn bring_back(
    settings: &mut AppSettings,
    kept: &Kept,
    id: &str,
    platform: KeyPlatform,
) -> Result<TemplateUndo, String> {
    let state = previous(settings, Some(kept), id, platform).ok_or("nothing to bring back")?;
    restore(settings, Some(kept), id, &state.id, platform).map_err(|refused| refused.code)
}

/// What the lists of `values` make in `settings` on `platform`.
fn made(settings: &AppSettings, values: &ProfileValues, platform: KeyPlatform) -> Workflow {
    let made = from_lists(
        values,
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    );
    whole(&made.workflow)
}

fn sha_of(settings: &AppSettings, values: &ProfileValues, platform: KeyPlatform) -> String {
    checksum(
        values,
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    )
}

/// The checksum of `values` as a workflow a person changed notes it.
fn changed_sha_of(settings: &AppSettings, values: &ProfileValues, platform: KeyPlatform) -> String {
    changed_checksum(
        values,
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    )
}

/// `workflow` in its file form as one a person changed beside `values`,
/// whose steps say who checks the names.
fn noted_changed(
    workflow: &Workflow,
    settings: &AppSettings,
    values: &ProfileValues,
    platform: KeyPlatform,
) -> Value {
    let sha256 = changed_sha_of(settings, values, platform);
    let mut stored = stored_form(workflow, &sha256, false);
    stored[FROM_LISTS]["names_check"] = json!(values.word_list_llm_check);
    stored
}

/// `settings` as they were before the workflow: none anywhere, and no
/// profile naming it as its own.
fn as_before(mut settings: AppSettings) -> Value {
    settings.workflow = None;
    if let Some(defaults) = settings.default_values.as_mut() {
        defaults.workflow = None;
    }
    for profile in settings.profiles.iter_mut() {
        profile.values.workflow = None;
        profile.own.remove(FIELD);
    }
    serde_json::to_value(settings).unwrap()
}

/// `workflow` is what the lists make (`made`), its circles under the numbers
/// they had before ([`crate::workflow::numbers`]).
pub(super) fn is_made(workflow: &Workflow, made: &Workflow, case: &str) {
    let same = crate::workflow::numbers::same_but_for_numbers(workflow, made);
    assert!(same, "{case}: {workflow:?} isn't {made:?}");
}

/// A workflow the lists can't say: the defaults' with an exit's step of
/// its own and a field this version doesn't know.
fn said_more(settings: &AppSettings, platform: KeyPlatform) -> Value {
    let defaults = settings.default_values.as_ref().unwrap();
    let mut workflow = made(settings, defaults, platform);
    workflow.exits[0].steps.push(Step::type_text("!"));
    workflow
        .extra
        .insert("drawn_by".to_string(), json!("a newer app"));
    let workflow = noting_entries(&workflow, settings, defaults, platform);
    noted_changed(&workflow, settings, defaults, platform)
}

/// `workflow` noting the entries its exits stand for in the lists of
/// `values`, as every changed workflow is stored
/// (`workflow::edit::STANDS_FOR`).
fn noting_entries(
    workflow: &Workflow,
    settings: &AppSettings,
    values: &ProfileValues,
    platform: KeyPlatform,
) -> Workflow {
    let lists = from_lists(
        values,
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    );
    crate::workflow::edit::with_origins(workflow, &lists)
}

// ---- 2a: where it is stored ----------------------------------------------

/// Off, the setting "Forward Typed Keys" of a file makes them a person's own,
/// no end of which appends what was typed meanwhile.
#[test]
fn every_layer_of_every_file_holds_the_workflow_its_lists_make_on_every_system_and_library() {
    for (version, stored) in every_file() {
        let off = stored["forward_typed_keys"] == false;
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let mut stored = stored.clone();
                stored["keyboard_implementation"] = serde_json::to_value(library).unwrap();
                let settings = crate::settings::loaded_for(&facts(platform), stored);
                assert_eq!(settings.keyboard_implementation, library);
                for (id, values) in layers(&settings) {
                    let case = format!("{version}, {id}, {platform:?}, {library:?}");
                    // One a file has already stays as it is there.
                    let workflow = whole(&workflow_of(&values));
                    let made = made(&settings, &values, platform);
                    let hold_ms = settings.hold_threshold_ms;
                    let (made, sha256) = match off {
                        true => (
                            switched_off(&made, &from_lists(&values, hold_ms, platform, library)),
                            changed_sha_of(&settings, &values, platform),
                        ),
                        false => (made, sha_of(&settings, &values, platform)),
                    };
                    is_made(&body(&workflow), &made, &case);
                    let note = from_lists_of(values.workflow.as_ref().unwrap()).unwrap();
                    assert_eq!(note.sha256, sha256, "{case}");
                    assert_eq!(note.lossless, !off, "{case}");
                    assert_eq!(note.sha256.len(), 64, "{case}");
                }
                // The flat copy is the layer's in use, by the layer itself
                // (review of W9: `values_of` gave the flat copy).
                let in_use = of_layer(&settings, &settings.active_profile_id)
                    .or_else(|| of_layer(&settings, DEFAULT_PROFILE_ID));
                assert_eq!(settings.workflow.as_ref(), in_use, "{version}, flat copy");
            }
        }
    }
}

#[test]
fn a_new_installation_holds_the_factorys_workflow() {
    for platform in SYSTEMS {
        let file = MemoryFile::default();
        let _ = crate::settings::load(&file);
        let stored = file.stored().unwrap();
        assert!(stored["default_values"][FIELD]["exits"].is_array());
        assert!(stored[FIELD]["exits"].is_array());
        let settings = crate::settings::loaded_for(&facts(platform), json!({}));
        let defaults = settings.default_values.clone().unwrap();
        assert_eq!(
            body(&workflow_of(&defaults)),
            made(&settings, &defaults, platform)
        );
    }
}

/// The settings of a new installation on this system with three profiles: one
/// with an own end shortcut, one with its own post-processing mode, one
/// that follows the defaults in its lists; the workflow then moved in.
fn three_profiles() -> AppSettings {
    let mut settings = three_profiles_before();
    let settled = settle(&mut settings, crate::settings::system_platform(), None);
    assert!(settled.changed);
    settings
}

/// [`three_profiles`] before the workflow.
fn three_profiles_before() -> AppSettings {
    let platform = crate::settings::system_platform();
    let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
    let defaults = settings.default_values.clone().unwrap();
    let mut ends = crate::profiles::Profile::new("profile_1795300000001", "Ends", defaults.clone());
    ends.values.end_keys[0].append_text = "{Enter}".to_string();
    ends.own_entries.insert(
        "end_keys".to_string(),
        crate::profile_layers::OwnEntries {
            own: [ends.values.end_keys[0].id.clone()].into(),
            off: Default::default(),
            gone: Default::default(),
        },
    );
    let mut mode =
        crate::profiles::Profile::new("profile_1795300000002", "Never", defaults.clone());
    mode.values.post_process_mode =
        if defaults.post_process_mode == crate::settings::PostProcessMode::Always {
            crate::settings::PostProcessMode::Never
        } else {
            crate::settings::PostProcessMode::Always
        };
    mode.own.insert("post_process_mode".to_string());
    mode.own.insert("audio_feedback".to_string());
    mode.values.audio_feedback = !defaults.audio_feedback;
    let mut follows =
        crate::profiles::Profile::new("profile_1795300000003", "Follows", defaults.clone());
    follows.own.insert("audio_feedback".to_string());
    follows.values.audio_feedback = !defaults.audio_feedback;
    settings.profiles = vec![ends, mode, follows];
    settings.active_profile_id = "profile_1795300000002".to_string();
    ProfileValues::from_settings(&settings).apply_to(&mut settings);
    layer(&settings, "profile_1795300000002").apply_to(&mut settings);
    serde_json::from_value(as_before(settings)).unwrap()
}

#[test]
fn a_profile_with_own_lists_or_mode_holds_its_own_workflow_and_every_other_follows() {
    let settings = three_profiles();
    let defaults = settings.default_values.clone().unwrap();
    let own = |id: &str| {
        settings
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .unwrap()
            .own
            .contains(FIELD)
    };
    assert!(own("profile_1795300000001"));
    assert!(own("profile_1795300000002"));
    assert!(!own("profile_1795300000003"));
    let follows = layer(&settings, "profile_1795300000003");
    assert_eq!(follows.workflow, defaults.workflow);
    for id in ["profile_1795300000001", "profile_1795300000002"] {
        let values = layer(&settings, id);
        assert_ne!(values.workflow, defaults.workflow, "{id}");
        assert_eq!(
            body(&workflow_of(&values)),
            made(&settings, &values, crate::settings::system_platform()),
            "{id}"
        );
    }
    // The flat copy is the profile's in use.
    assert_eq!(
        settings.workflow,
        layer(&settings, "profile_1795300000002").workflow
    );
}

#[test]
fn a_profile_that_follows_the_defaults_stores_no_workflow_and_keeps_none_beside_them() {
    let mut settings = three_profiles_before();
    let settled = settle(&mut settings, crate::settings::system_platform(), None);
    let follows = settings
        .profiles
        .iter()
        .find(|profile| profile.id == "profile_1795300000003")
        .unwrap();
    assert!(!follows.own.contains(FIELD));
    assert_eq!(follows.values.workflow, None);
    assert!(!settled.kept.layers.contains_key("profile_1795300000003"));
    // Those with their own store theirs, and keep them beside.
    for id in ["profile_1795300000001", "profile_1795300000002"] {
        let profile = settings.profiles.iter().find(|p| p.id == id).unwrap();
        assert!(profile.values.workflow.is_some(), "{id}");
        assert!(settled.kept.layers.contains_key(id), "{id}");
    }
    // In use, it is the defaults' that applies, as the flat copy says.
    settings.active_profile_id = "profile_1795300000003".to_string();
    let _ = settle(&mut settings, crate::settings::system_platform(), None);
    assert_eq!(
        settings.workflow.as_ref(),
        settings.default_values.as_ref().unwrap().workflow.as_ref()
    );
    // And a change through the old write paths keeps it without a copy.
    crate::profile_layers::route_flat(&mut settings);
    let follows = settings
        .profiles
        .iter()
        .find(|profile| profile.id == "profile_1795300000003")
        .unwrap();
    assert_eq!(follows.values.workflow, None);
}

/// How many bytes `value` takes in the file.
fn bytes_of(value: &Value) -> usize {
    serde_json::to_string(value).unwrap().len()
}

#[test]
fn the_settings_of_every_file_hold_a_workflow_only_where_a_layer_has_its_own() {
    for (version, stored) in every_file() {
        for facts in sessions() {
            // With profiles that follow the defaults, up to 21 layers.
            let mut with_followers = crate::settings::loaded_for(&facts, stored.clone());
            let defaults = with_followers.default_values.clone().unwrap();
            for n in with_followers.profiles.len()..20 {
                let id = format!("profile_17953000001{n:02}");
                let follower = crate::profiles::Profile::new(&id, "Follows", defaults.clone());
                with_followers.profiles.push(follower);
            }
            let with_followers = serde_json::to_value(with_followers).unwrap();
            let settings = crate::settings::loaded_for(&facts, with_followers);
            assert_eq!(settings.profiles.len(), 20);
            let written = serde_json::to_value(&settings).unwrap();
            let case = format!("{version}, {facts:?}");
            let own = |profile: &&crate::profiles::Profile| profile.own.contains(FIELD);
            let workflows = 1 + settings.profiles.iter().filter(own).count();
            // The defaults', each own one and the flat copy, nothing more.
            let largest = std::iter::once(&settings.default_values.as_ref().unwrap().workflow)
                .chain(settings.profiles.iter().map(|p| &p.values.workflow))
                .flatten()
                .map(bytes_of)
                .max()
                .unwrap();
            let before = bytes_of(&as_before(settings.clone()));
            let after = bytes_of(&written);
            assert!(
                after <= before + (workflows + 1) * (largest + 64),
                "{case}: {after} bytes, {before} without workflows, {workflows} workflows of at most {largest}"
            );
            for profile in &settings.profiles {
                if own(&profile) {
                    assert!(profile.values.workflow.is_some(), "{case}, {}", profile.id);
                } else {
                    assert_eq!(profile.values.workflow, None, "{case}, {}", profile.id);
                }
            }
        }
    }
}

#[test]
fn the_workflows_wait_aside_while_the_settings_are_completed_and_come_back_as_stored() {
    let mut stored = file("0.12.0");
    // One no layer could make, so that a copy from elsewhere would show.
    stored["profiles"][0]["values"][FIELD]["drawn_by"] = json!("a newer app");
    let mut taken = stored.clone();
    let aside = Aside::take(&mut taken);
    assert_eq!(taken[FIELD], Value::Null);
    assert_eq!(taken["default_values"][FIELD], Value::Null);
    assert_eq!(taken["profiles"][0]["values"][FIELD], Value::Null);
    let mut settings: AppSettings = serde_json::from_value(taken).unwrap();
    // A profile gone meanwhile takes its workflow with it.
    let gone = settings.profiles.remove(1);
    aside.put_back(&mut settings);
    assert_eq!(settings.workflow.as_ref(), Some(&stored[FIELD]));
    assert_eq!(
        settings.default_values.as_ref().unwrap().workflow.as_ref(),
        Some(&stored["default_values"][FIELD])
    );
    assert_eq!(
        settings.profiles[0].values.workflow.as_ref(),
        Some(&stored["profiles"][0]["values"][FIELD])
    );
    assert!(settings
        .profiles
        .iter()
        .all(|profile| profile.id != gone.id));
    // Completed as at a start, every layer holds what was stored.
    let completed = crate::settings::loaded_before_workflows_for(
        &facts(crate::settings::system_platform()),
        stored.clone(),
    );
    assert_eq!(
        completed.profiles[0].values.workflow.as_ref(),
        Some(&stored["profiles"][0]["values"][FIELD])
    );
}

// ---- 2b: the move at the update ------------------------------------------

#[test]
fn the_move_leaves_every_other_value_of_every_file_as_it_was_probe_2() {
    for (version, stored) in every_file() {
        for facts in sessions() {
            let before = crate::settings::loaded_before_workflows_for(&facts, stored.clone());
            let after = crate::settings::loaded_for(&facts, stored.clone());
            assert!(
                after.default_values.as_ref().unwrap().workflow.is_some(),
                "{version}"
            );
            // A file of this version holds its workflows already.
            assert_eq!(as_before(after), as_before(before), "{version}, {facts:?}");
        }
    }
}

#[test]
fn the_move_keeps_the_lists_and_the_mode_in_the_file_and_is_written_once() {
    let old = file("0.11.0");
    let memory = MemoryFile::holding(old.clone());
    let settings = crate::settings::load(&memory);
    let written = memory.stored().unwrap();
    let lists = ["start_keys", "hold_keys", "end_keys", "instruction_keys"];
    let before = crate::settings::loaded_before_workflows_for(&SystemFacts::default(), old.clone());
    let before = serde_json::to_value(before).unwrap();
    for name in lists.iter().chain(&["post_process_mode"]) {
        assert_eq!(written[name], before[name], "{name}");
        assert_eq!(
            written["default_values"][name], before["default_values"][name],
            "{name}"
        );
        for (index, profile) in written["profiles"].as_array().unwrap().iter().enumerate() {
            assert_eq!(
                profile["values"][name], before["profiles"][index]["values"][name],
                "{name}"
            );
        }
    }
    assert!(written["default_values"][FIELD].is_object());
    // Every workflow kept beside, with its checksum.
    let kept = Kept::read(&memory.kept().expect("workflows.json")).unwrap();
    for (id, values) in layers(&settings) {
        let layer = &kept.layers[&id];
        assert_eq!(Some(&layer.workflow), values.workflow.as_ref(), "{id}");
        assert_eq!(
            layer.sha256,
            sha_of(&settings, &values, crate::settings::system_platform()),
            "{id}"
        );
    }
    assert!(replaced_in(&kept).is_empty());
    // A second start changes nothing.
    let writes = memory.writes();
    let kept_before = memory.kept();
    let again = crate::settings::load(&memory);
    assert_eq!(memory.writes(), writes);
    assert_eq!(memory.kept(), kept_before);
    assert_eq!(
        serde_json::to_value(again).unwrap(),
        serde_json::to_value(settings).unwrap()
    );
}

// ---- 2d: an older app and back --------------------------------------------

#[test]
fn back_from_an_older_app_that_left_the_lists_the_kept_workflow_comes_back() {
    let platform = crate::settings::system_platform();
    let memory = MemoryFile::holding(file("0.11.0"));
    let settings = crate::settings::load(&memory);
    // A workflow the lists can't say, as a newer state left it.
    let more = said_more(&settings, platform);
    crate::settings::update(&memory, |settings| {
        settings.default_values.as_mut().unwrap().workflow = Some(more.clone());
        Ok(())
    })
    .unwrap();
    let stored = memory.stored().unwrap();
    assert_eq!(stored["default_values"][FIELD], more);
    // The older app writes the file back without any workflow.
    let older = MemoryFile::holding(without_workflows(stored)).with_kept(memory.kept().unwrap());
    let back = crate::settings::load(&older);
    assert_eq!(back.default_values.unwrap().workflow, Some(more));
    let kept = Kept::read(&older.kept().unwrap()).unwrap();
    assert!(replaced_in(&kept).is_empty());
}

#[test]
fn back_from_an_older_app_that_changed_the_lists_they_apply_and_the_earlier_one_can_be_brought_back(
) {
    let platform = crate::settings::system_platform();
    let memory = MemoryFile::holding(file("0.11.0"));
    let settings = crate::settings::load(&memory);
    // One that runs: only such a one can be brought back.
    let before = settings.default_values.clone().unwrap();
    let mut more = made(&settings, &before, platform);
    more.hold_ms += 100;
    let more = noting_entries(&more, &settings, &before, platform);
    let more = noted_changed(&more, &settings, &before, platform);
    crate::settings::update(&memory, |settings| {
        settings.default_values.as_mut().unwrap().workflow = Some(more.clone());
        Ok(())
    })
    .unwrap();
    // The older app changed an end shortcut of the defaults.
    let mut stored = without_workflows(memory.stored().unwrap());
    stored["default_values"]["end_keys"][0]["append_text"] = json!("{Tab}");
    let older = MemoryFile::holding(stored).with_kept(memory.kept().unwrap());
    let back = crate::settings::load(&older);
    let defaults = back.default_values.clone().unwrap();
    assert_eq!(defaults.end_keys[0].append_text, "{Tab}");
    assert_eq!(
        body(&workflow_of(&defaults)),
        made(&back, &defaults, platform)
    );
    let kept = Kept::read(&older.kept().unwrap()).unwrap();
    assert_eq!(replaced_in(&kept), [DEFAULT_PROFILE_ID]);
    // And it can be brought back.
    let mut settings = back;
    bring_back(&mut settings, &kept, DEFAULT_PROFILE_ID, platform).unwrap();
    let restored = workflow_of(settings.default_values.as_ref().unwrap());
    assert_eq!(
        body(&restored),
        body(&Workflow::from_json(&more).unwrap()),
        "the earlier workflow is back"
    );
    let note = from_lists_of(
        settings
            .default_values
            .as_ref()
            .unwrap()
            .workflow
            .as_ref()
            .unwrap(),
    )
    .unwrap();
    assert!(!note.lossless);
    assert_eq!(
        note.sha256,
        changed_sha_of(
            &settings,
            settings.default_values.as_ref().unwrap(),
            platform
        )
    );
    // What is previous now is what the lists made before it was changed.
    let now = previous(&settings, Some(&kept), DEFAULT_PROFILE_ID, platform).unwrap();
    assert_ne!(now.workflow(), Some(&more));
    // It stays the source at the next settling.
    let before = settings.default_values.as_ref().unwrap().workflow.clone();
    let _ = settle(&mut settings, platform, Some(&kept));
    assert_eq!(settings.default_values.unwrap().workflow, before);
}

#[test]
fn a_change_of_the_lists_here_makes_the_workflow_anew_and_offers_nothing() {
    let platform = crate::settings::system_platform();
    let memory = MemoryFile::holding(file("0.11.0"));
    let _ = crate::settings::load(&memory);
    crate::settings::update(&memory, |settings| {
        settings.default_values.as_mut().unwrap().end_keys[0].append_text = "{Tab}".to_string();
        crate::profile_layers::propagate(settings);
        Ok(())
    })
    .unwrap();
    let stored = crate::settings::load(&memory);
    let defaults = stored.default_values.clone().unwrap();
    assert_eq!(defaults.end_keys[0].append_text, "{Tab}");
    assert_eq!(
        body(&workflow_of(&defaults)),
        made(&stored, &defaults, platform)
    );
    assert_eq!(
        from_lists_of(defaults.workflow.as_ref().unwrap())
            .unwrap()
            .sha256,
        sha_of(&stored, &defaults, platform)
    );
    let kept = Kept::read(&memory.kept().unwrap()).unwrap();
    assert!(replaced_in(&kept).is_empty());
    assert_eq!(
        kept.layers[DEFAULT_PROFILE_ID].workflow,
        defaults.workflow.unwrap()
    );
}

// ---- What this version doesn't know --------------------------------------

#[test]
fn an_unknown_step_is_kept_and_written_back_and_its_box_alone_never_runs() {
    let platform = crate::settings::system_platform();
    let memory = MemoryFile::holding(file("0.11.0"));
    let settings = crate::settings::load(&memory);
    let defaults = settings.default_values.clone().unwrap();
    let mut workflow = made(&settings, &defaults, platform);
    let known = noting_entries(&workflow, &settings, &defaults, platform);
    let known = noted_changed(&known, &settings, &defaults, platform);
    let mut step = Step::of(Action::Unknown("speak_aloud".to_string()));
    step.extra.insert("voice".to_string(), json!("Anna"));
    workflow.exits[0].steps.push(step);
    let workflow = noting_entries(&workflow, &settings, &defaults, platform);
    let unknown = noted_changed(&workflow, &settings, &defaults, platform);
    crate::settings::update(&memory, |settings| {
        settings.default_values.as_mut().unwrap().workflow = Some(unknown.clone());
        Ok(())
    })
    .unwrap();
    let again = crate::settings::load(&memory);
    let defaults = again.default_values.clone().unwrap();
    assert_eq!(defaults.workflow, Some(unknown.clone()));
    assert_eq!(
        memory.stored().unwrap()["default_values"][FIELD]["exits"][0]["steps"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["voice"],
        json!("Anna")
    );
    // The checks call the unknown step an error: its box doesn't run, and every
    // other one does.
    let problems = check(
        &Workflow::from_json(&unknown).unwrap(),
        &CheckContext::new(platform, again.keyboard_implementation),
    );
    assert!(errors(&problems)
        .iter()
        .any(|problem| matches!(problem, Problem::UnknownStep { .. })));
    let running = |workflow: &Value| -> Vec<String> {
        let values = ProfileValues {
            workflow: Some(workflow.clone()),
            ..defaults.clone()
        };
        let library = again.keyboard_implementation;
        let (made, source) = runs(&values, again.hold_threshold_ms, platform, library);
        assert_eq!(source, Source::Stored);
        let (made, _) = what_runs(made);
        made.workflow
            .exits
            .into_iter()
            .map(|exit| exit.id)
            .collect()
    };
    let mut others = running(&known);
    others.retain(|id| *id != workflow.exits[0].id);
    assert_eq!(running(&unknown), others);
}

#[test]
fn a_workflow_of_a_newer_form_is_kept_as_it_was() {
    let platform = crate::settings::system_platform();
    let memory = MemoryFile::holding(file("0.11.0"));
    let settings = crate::settings::load(&memory);
    let defaults = settings.default_values.clone().unwrap();
    let newer = json!({
        "format": 2,
        "circles": [{ "nr": 7 }],
        "from_lists": { "sha256": changed_sha_of(&settings, &defaults, platform), "lossless": false },
    });
    crate::settings::update(&memory, |settings| {
        settings.default_values.as_mut().unwrap().workflow = Some(newer.clone());
        Ok(())
    })
    .unwrap();
    let again = crate::settings::load(&memory);
    assert_eq!(again.default_values.unwrap().workflow, Some(newer));
}

// ---- Salvage -----------------------------------------------------------------

#[test]
fn a_workflow_that_cant_be_read_is_made_anew_from_the_lists_and_nothing_else_is_lost() {
    let platform = crate::settings::system_platform();
    let mut stored = file("0.11.0");
    let before = crate::settings::loaded_before_workflows_for(&facts(platform), stored.clone());
    // The flat copy names the in-use layer's; it is never routed.
    stored[FIELD] = json!(42);
    stored["default_values"][FIELD] = json!({ "format": 1, "exits": "none" });
    for profile in stored["profiles"].as_array_mut().unwrap() {
        profile["values"][FIELD] = json!("broken");
    }
    // Another value that doesn't read makes the whole store a salvage.
    let mut broken = stored.clone();
    broken["overlay_position"] = json!(7);
    for stored in [stored, broken] {
        let memory = MemoryFile::holding(stored.clone());
        let settings = crate::settings::load(&memory);
        for (id, values) in layers(&settings) {
            assert_eq!(
                body(&workflow_of(&values)),
                made(&settings, &values, platform),
                "{id}"
            );
        }
        let mut expected = serde_json::to_value(&before).unwrap();
        let mut got = as_before(settings.clone());
        if stored.get("overlay_position") == Some(&json!(7)) {
            // The salvage drops the broken value, nothing else.
            expected["overlay_position"] = Value::Null;
            got["overlay_position"] = Value::Null;
        }
        assert_eq!(got, expected);
        // What didn't read is kept beside, to restore.
        let kept = Kept::read(&memory.kept().unwrap()).unwrap();
        assert_eq!(
            kept.layers[DEFAULT_PROFILE_ID]
                .earlier
                .as_ref()
                .map(|earlier| earlier.workflow.clone()),
            Some(json!({ "format": 1, "exits": "none" }))
        );
    }
}

// ---- What runs ---------------------------------------------------------------

#[test]
fn the_stored_workflow_runs_where_it_is_what_the_lists_make() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut stored = file("0.11.0");
            stored["keyboard_implementation"] = serde_json::to_value(library).unwrap();
            let settings = crate::settings::loaded_for(&facts(platform), stored);
            for (id, values) in layers(&settings) {
                let (made_now, source) =
                    runs(&values, settings.hold_threshold_ms, platform, library);
                assert_eq!(source, Source::Stored, "{id} {platform:?} {library:?}");
                let lists = from_lists(&values, settings.hold_threshold_ms, platform, library);
                assert_eq!(made_now.workflow, whole(&lists.workflow));
                assert_eq!(made_now.origins, lists.origins);
                // The other library's lists run, made for it.
                let other = LIBRARIES
                    .into_iter()
                    .find(|other| *other != library)
                    .unwrap();
                let (_, source) = runs(&values, settings.hold_threshold_ms, platform, other);
                assert_eq!(source, Source::Lists);
            }
        }
    }
}

// ---- The window ----------------------------------------------------------------

#[test]
fn the_window_sees_no_workflow_and_no_profile_names_one_its_lists_make_as_its_own() {
    let mut settings = three_profiles();
    assert!(settings.profiles[0].own.contains(FIELD));
    for_window(&mut settings);
    let value = serde_json::to_value(&settings).unwrap();
    assert_eq!(value[FIELD], Value::Null);
    assert_eq!(value["default_values"][FIELD], Value::Null);
    for profile in &settings.profiles {
        assert!(profile.values.workflow.is_none());
        assert!(!profile.own.contains(FIELD));
    }
    // Nor among the fields it couples.
    assert!(crate::profile_layers::fields()
        .iter()
        .any(|field| field.name == FIELD));
    assert!(!window_fields().iter().any(|field| field.name == FIELD));
}

// ---- Profiles exported and imported --------------------------------------------

#[test]
fn an_exported_profile_carries_its_workflow_and_imports_with_it() {
    let mut settings = three_profiles();
    let id = "profile_1795300000001";
    let source = layer(&settings, id);
    let text = crate::profile_transfer::build_export(&settings, id, "Defaults", None).unwrap();
    let file: Value = serde_saphyr::from_str(&text).unwrap();
    assert_eq!(
        file["profile"]["values"][FIELD]["exits"],
        source.workflow.as_ref().unwrap()["exits"]
    );
    let (mut profile, key) = crate::profile_transfer::read_import(&text, None).unwrap();
    crate::profile_transfer::prepare_import_values(&text, &mut profile.values, &settings);
    let result = crate::profile_transfer::apply_import(
        &mut settings,
        profile,
        key,
        crate::profile_transfer::KeyConflictChoice::Keep,
        "Defaults",
        1_795_400_000_000,
    );
    // As the import is stored (`settings::update`).
    let id = result.profile.unwrap().id;
    let _ = settle(&mut settings, crate::settings::system_platform(), None);
    let imported = settings
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .cloned()
        .unwrap();
    assert!(imported.own.contains(FIELD));
    assert_eq!(
        body(&workflow_of(&imported.values)),
        body(&workflow_of(&source))
    );
    assert_eq!(
        imported.values.workflow,
        layer(&settings, &imported.id).workflow
    );
}

#[test]
fn a_profile_file_from_before_imports_as_today_and_gets_its_workflow_from_its_lists() {
    let platform = crate::settings::system_platform();
    let mut settings = three_profiles();
    let text =
        crate::profile_transfer::build_export(&settings, "profile_1795300000001", "Defaults", None)
            .unwrap();
    let mut file: Value = serde_saphyr::from_str(&text).unwrap();
    file["profile"]["values"]
        .as_object_mut()
        .unwrap()
        .remove(FIELD);
    file["profile"]["values"]["end_keys"][0]["append_text"] = json!("{Tab}");
    let text = serde_saphyr::to_string(&file).unwrap();
    let (mut profile, key) = crate::profile_transfer::read_import(&text, None).unwrap();
    crate::profile_transfer::prepare_import_values(&text, &mut profile.values, &settings);
    let result = crate::profile_transfer::apply_import(
        &mut settings,
        profile,
        key,
        crate::profile_transfer::KeyConflictChoice::Keep,
        "Defaults",
        1_795_400_000_000,
    );
    // As the import is stored (`settings::update`).
    let id = result.profile.unwrap().id;
    let _ = settle(&mut settings, crate::settings::system_platform(), None);
    let imported = settings
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .cloned()
        .unwrap();
    assert_eq!(imported.values.end_keys[0].append_text, "{Tab}");
    assert!(imported.own.contains(FIELD));
    assert_eq!(
        body(&workflow_of(&imported.values)),
        made(&settings, &imported.values, platform)
    );
}

// ---- An older app reads the new file -------------------------------------------

/// The path of every object in `value`, parents first.
fn object_paths(value: &Value, path: &mut Vec<String>, found: &mut Vec<Vec<String>>) {
    match value {
        Value::Object(map) => {
            found.push(path.clone());
            for (key, item) in map {
                path.push(key.clone());
                object_paths(item, path, found);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(index.to_string());
                object_paths(item, path, found);
                path.pop();
            }
        }
        _ => {}
    }
}

fn at<'a>(value: &'a mut Value, path: &[String]) -> &'a mut Value {
    path.iter().fold(value, |value, key| match value {
        Value::Array(items) => &mut items[key.parse::<usize>().unwrap()],
        other => &mut other[key.as_str()],
    })
}

const UNKNOWN: &str = "x_from_a_newer_app";

#[test]
fn no_settings_type_refuses_a_field_it_doesnt_know_so_an_older_app_reads_the_new_file() {
    // As an older app reads `workflow`: a field it doesn't know, in every
    // object of the file. An object that is a map (the bindings, a
    // provider's models) takes it as an entry of its own and may refuse its
    // value, which is no unknown field; a type with `deny_unknown_fields`
    // would name the field.
    for (version, stored) in every_file() {
        let moved = crate::settings::loaded_for(&SystemFacts::default(), stored);
        let mut value = serde_json::to_value(&moved).unwrap();
        let mut paths = Vec::new();
        object_paths(&value, &mut Vec::new(), &mut paths);
        let mut structs = 0;
        for path in paths {
            let object = at(&mut value, &path).as_object_mut().unwrap();
            object.insert(UNKNOWN.to_string(), json!(1));
            if let Err(error) = serde_json::from_value::<AppSettings>(value.clone()) {
                let error = error.to_string();
                assert!(!error.contains(UNKNOWN), "{version} at {path:?}: {error}");
                at(&mut value, &path)
                    .as_object_mut()
                    .unwrap()
                    .remove(UNKNOWN);
            } else {
                structs += 1;
            }
        }
        assert!(
            structs > 100,
            "{version}: only {structs} objects took the field"
        );
        let mut read: AppSettings = serde_json::from_value(value).unwrap();
        // To the windows' sizes it is one more window's, which stays.
        assert_eq!(read.window_zoom.windows.remove(UNKNOWN), Some(1));
        // The workflow itself keeps what it was given, as read.
        assert_eq!(as_before(read), as_before(moved), "{version}");
    }
}

// ---- A read without a change (review of W9, 2026-12-20) -------------------

/// Every `get_settings`, a dictation's start among them, is a load: once a
/// load found the settings settled, a load at the same generation reads
/// no kept workflows, writes nothing and gives the same settings.
#[test]
fn a_load_after_a_settled_one_reads_no_kept_workflows_and_settles_nothing() {
    let memory = MemoryFile::holding(file("0.11.0"));
    let moved = crate::settings::load(&memory);
    let reads = memory.kept_reads();
    let writes = memory.writes();
    let kept = memory.kept();
    for _ in 0..3 {
        let again = crate::settings::load(&memory);
        assert_eq!(
            serde_json::to_value(&again).unwrap(),
            serde_json::to_value(&moved).unwrap()
        );
    }
    assert_eq!(
        memory.kept_reads(),
        reads,
        "the kept workflows were read again"
    );
    assert_eq!(memory.writes(), writes);
    assert_eq!(memory.kept(), kept);
}

/// A write the load didn't make (an older app's file, read anew) settles
/// again: the workflow moves in once more.
#[test]
fn a_load_after_the_settings_were_written_settles_again() {
    let memory = MemoryFile::holding(file("0.11.0"));
    let _ = crate::settings::load(&memory);
    let _ = crate::settings::load(&memory);
    let stored = without_workflows(memory.stored().unwrap());
    crate::settings::SettingsFile::write(&memory, stored);
    let reads = memory.kept_reads();
    let again = crate::settings::load(&memory);
    assert!(memory.kept_reads() > reads);
    assert!(again.default_values.unwrap().workflow.is_some());
    assert!(memory.stored().unwrap()["default_values"][FIELD].is_object());
}

/// Kept workflows written anew settle again as well.
#[test]
fn a_load_after_the_kept_workflows_were_written_settles_again() {
    let memory = MemoryFile::holding(file("0.11.0"));
    let _ = crate::settings::load(&memory);
    let _ = crate::settings::load(&memory);
    let kept = memory.kept().unwrap();
    crate::settings::SettingsFile::keep_workflows(&memory, kept);
    let reads = memory.kept_reads();
    let _ = crate::settings::load(&memory);
    assert!(memory.kept_reads() > reads);
}

/// A change through `update` settles what it writes; the load after it
/// reads the change and settles no more after that one.
#[test]
fn a_load_after_a_change_sees_the_change() {
    let memory = MemoryFile::holding(file("0.11.0"));
    let _ = crate::settings::load(&memory);
    crate::settings::update(&memory, |settings| {
        settings.default_values.as_mut().unwrap().end_keys[0].append_text = "{Tab}".into();
        Ok(())
    })
    .unwrap();
    let after = crate::settings::load(&memory);
    let defaults = after.default_values.clone().unwrap();
    assert_eq!(defaults.end_keys[0].append_text, "{Tab}");
    assert_eq!(
        body(&workflow_of(&defaults)),
        made(&after, &defaults, crate::settings::system_platform())
    );
    let reads = memory.kept_reads();
    let _ = crate::settings::load(&memory);
    let _ = crate::settings::load(&memory);
    assert_eq!(memory.kept_reads(), reads);
}
