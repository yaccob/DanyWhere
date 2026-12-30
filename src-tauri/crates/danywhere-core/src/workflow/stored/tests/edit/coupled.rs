//! A profile's changed workflow among its own values: the window counts it,
//! and "to the defaults" couples it again, alone or with the whole profile.

use super::*;
use crate::settings::AppSettings;
use crate::workflow::planned::{replaced_by, PlannedChange};

/// The settings with an end in the diagram of profile `id` on a key that its
/// lists don't have.
fn changed_in(id: &str) -> MemoryFile {
    let memory = MemoryFile::holding(serde_json::to_value(three_profiles_before()).unwrap());
    let settings = crate::settings::load(&memory);
    let end = press_end(&settings, id);
    change_stored(
        &memory,
        id,
        Edit::Several {
            edits: vec![
                Edit::SetEvent {
                    exit: end.id.clone(),
                    on: On::Press,
                    keys: Some("f5".to_string()),
                },
                Edit::SetTarget {
                    exit: end.id,
                    to: crate::workflow::edit::Target::Circle(crate::workflow::REST),
                },
            ],
        },
    );
    assert!(!note(&crate::settings::load(&memory), id).lossless);
    memory
}

fn profile<'a>(settings: &'a AppSettings, id: &str) -> &'a crate::profiles::Profile {
    settings.profiles.iter().find(|p| p.id == id).unwrap()
}

/// What profile `id` holds of its own, as the window sees it.
fn own_in_the_window(memory: &MemoryFile, id: &str) -> Vec<String> {
    let mut settings = crate::settings::load(memory);
    for_window(&mut settings);
    assert!(profile(&settings, id).values.workflow.is_none());
    profile(&settings, id).own.iter().cloned().collect()
}

fn reset(memory: &MemoryFile, id: &str, fields: Option<&[&str]>) {
    crate::settings::update(memory, |settings| match fields {
        Some(fields) => {
            let fields: Vec<String> = fields.iter().map(|field| field.to_string()).collect();
            crate::profile_layers::reset_values(settings, id, &fields)
        }
        None => crate::profile_layers::reset_profile(settings, id),
    })
    .unwrap();
}

#[test]
fn the_window_counts_a_changed_workflow_among_a_profile_s_own_values() {
    let memory = changed_in(FOLLOWS);
    assert_eq!(
        own_in_the_window(&memory, FOLLOWS),
        ["audio_feedback", FIELD]
    );
    // One the profile's own end makes counts by that end alone.
    assert_eq!(own_in_the_window(&memory, WORK), Vec::<String>::new());
    assert!(profile(&crate::settings::load(&memory), WORK)
        .own
        .contains(FIELD));
}

#[test]
fn a_changed_workflow_that_is_all_a_profile_has_of_its_own_goes_back_to_the_defaults() {
    for fields in [Some(&[FIELD][..]), None] {
        let memory = changed_in(FOLLOWS);
        reset(&memory, FOLLOWS, Some(&["audio_feedback"]));
        assert_eq!(own_in_the_window(&memory, FOLLOWS), [FIELD]);
        let settings = crate::settings::load(&memory);
        let changed = layer(&settings, FOLLOWS).workflow.unwrap();
        // The window asks first, and what the answer names is this profile.
        let planned = match fields {
            Some(fields) => PlannedChange::ResetValues {
                id: FOLLOWS.to_string(),
                fields: fields.iter().map(|field| field.to_string()).collect(),
            },
            None => PlannedChange::ResetProfile {
                id: FOLLOWS.to_string(),
            },
        };
        assert_eq!(
            replaced_by(&settings, None, &[planned], platform()).layers,
            [FOLLOWS]
        );
        reset(&memory, FOLLOWS, fields);
        let settings = crate::settings::load(&memory);
        assert!(profile(&settings, FOLLOWS).own.is_empty());
        assert!(profile(&settings, FOLLOWS).values.workflow.is_none());
        assert_eq!(
            layer(&settings, FOLLOWS).workflow,
            layer(&settings, DEFAULT_PROFILE_ID).workflow
        );
        assert_eq!(own_in_the_window(&memory, FOLLOWS), Vec::<String>::new());
        // It stays restorable.
        assert_eq!(
            earlier_of(&memory, FOLLOWS).map(|w| w["exits"].clone()),
            Some(changed["exits"].clone())
        );
    }
}

#[test]
fn beside_shortcuts_of_the_profile_s_own_the_workflow_goes_back_to_what_they_make() {
    let (memory, _) = work_changed();
    assert_eq!(own_in_the_window(&memory, WORK), [FIELD]);
    let ends = profile(&crate::settings::load(&memory), WORK)
        .own_entries
        .clone();
    reset(&memory, WORK, Some(&[FIELD]));
    let settings = crate::settings::load(&memory);
    assert_eq!(profile(&settings, WORK).own_entries, ends);
    assert!(note(&settings, WORK).lossless);
    assert_eq!(own_in_the_window(&memory, WORK), Vec::<String>::new());
    // The whole profile's reset takes the shortcuts along.
    let (memory, _) = work_changed();
    reset(&memory, WORK, None);
    let settings = crate::settings::load(&memory);
    assert!(profile(&settings, WORK).own_entries.is_empty());
    assert!(profile(&settings, WORK).own.is_empty());
}

#[test]
fn coupled_twice_before_it_settles_a_changed_workflow_is_still_kept_to_restore() {
    let (memory, changed) = work_changed();
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::reset_values(settings, WORK, &[FIELD.to_string()])?;
        crate::profile_layers::reset_profile(settings, WORK)
    })
    .unwrap();
    assert_eq!(
        earlier_of(&memory, WORK).map(|w| w["exits"].clone()),
        Some(changed["exits"].clone())
    );
}
