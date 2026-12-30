//! What is kept of a workflow the lists replaced and for whom, the values a recording's kept
//! workflow ends with, and a changed workflow beside a change of the hold
//! time or the keyboard library.

use super::*;
use crate::settings::PostProcessMode;

/// Gives the defaults another mode, which a profile without one of its own
/// follows: its lists do something else then.
fn another_mode_in_the_defaults(memory: &MemoryFile) {
    crate::settings::update(memory, |settings| {
        let mode = match layer(settings, DEFAULT_PROFILE_ID).post_process_mode {
            PostProcessMode::Always => PostProcessMode::WithInstructionKey,
            _ => PostProcessMode::Always,
        };
        crate::profile_layers::set_value(
            settings,
            &Scope::Defaults,
            "post_process_mode",
            serde_json::to_value(mode).unwrap(),
        )
    })
    .unwrap();
}

/// The same as an older app stores it, which knows the lists alone, and read
/// here again.
fn another_mode_by_an_older_app(memory: &MemoryFile) -> MemoryFile {
    let mut stored = memory.stored().unwrap();
    let other = match stored["default_values"]["post_process_mode"].as_str() {
        Some("always") => "with_instruction_key",
        _ => "always",
    };
    stored["default_values"]["post_process_mode"] = json!(other);
    for profile in stored["profiles"].as_array_mut().unwrap() {
        let own = profile["own"].as_array().unwrap();
        if !own.contains(&json!("post_process_mode")) {
            profile["values"]["post_process_mode"] = json!(other);
        }
    }
    let memory = MemoryFile::holding(stored).with_kept(memory.kept().unwrap());
    let _ = crate::settings::load(&memory);
    memory
}

#[test]
fn two_changed_workflows_replaced_one_after_the_other_both_stay_restorable() {
    let (memory, first) = work_changed();
    let memory = another_mode_by_an_older_app(&memory);
    assert_eq!(earlier_of(&memory, WORK), Some(first.clone()));
    let settings = crate::settings::load(&memory);
    let end = press_end(&settings, WORK);
    change_stored(
        &memory,
        WORK,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f6".to_string()),
        },
    );
    let second = layer(&crate::settings::load(&memory), WORK)
        .workflow
        .unwrap();
    assert!(!note(&crate::settings::load(&memory), WORK).lossless);
    let memory = another_mode_by_an_older_app(&memory);
    let kept = kept_of(&memory);
    assert_eq!(earlier_of(&memory, WORK), Some(second.clone()));
    let older: Vec<&Value> = kept.layers[WORK]
        .older
        .iter()
        .map(|earlier| &earlier.workflow)
        .collect();
    assert_eq!(older, vec![&first], "the first one replaced stays");
    // Brought back, it is the newest.
    let mut settings = crate::settings::load(&memory);
    bring_back(&mut settings, &kept, WORK, platform()).unwrap();
    assert_eq!(
        bare(&workflow_of(&layer(&settings, WORK))),
        bare(&Workflow::from_json(&second).unwrap())
    );
}

#[test]
fn a_lossless_workflow_of_a_newer_form_replaced_takes_no_earlier_one_away() {
    let (memory, first) = work_changed();
    let memory = another_mode_by_an_older_app(&memory);
    assert_eq!(earlier_of(&memory, WORK), Some(first.clone()));
    let settings = crate::settings::load(&memory);
    let values = layer(&settings, WORK);
    let newer = json!({
        "format": 2,
        "circles": [{ "nr": 7 }],
        "from_lists": { "sha256": sha_of(&settings, &values, platform()), "lossless": true },
    });
    // As a newer build wrote it into the file, which the next read finds.
    let mut stored = memory.stored().unwrap();
    for profile in stored["profiles"].as_array_mut().unwrap() {
        if profile["id"] == WORK {
            profile["values"]["workflow"] = newer.clone();
        }
    }
    let memory = MemoryFile::holding(stored).with_kept(memory.kept().unwrap());
    crate::settings::update(&memory, |_| Ok(())).unwrap();
    let kept = kept_of(&memory);
    assert_eq!(earlier_of(&memory, WORK), Some(newer));
    let older: Vec<&Value> = kept.layers[WORK]
        .older
        .iter()
        .map(|earlier| &earlier.workflow)
        .collect();
    assert_eq!(older, vec![&first]);
}

#[test]
fn a_deleted_profile_s_changed_workflow_goes_with_it() {
    let (memory, _) = work_changed();
    another_mode_in_the_defaults(&memory);
    assert!(kept_of(&memory).layers.contains_key(WORK));
    crate::settings::update(&memory, |settings| {
        crate::profiles::delete(settings, WORK, false).map(|_| ())
    })
    .unwrap();
    assert!(!kept_of(&memory).layers.contains_key(WORK));
    // A profile the settings didn't lose by a change keeps its own.
    let (memory, own) = work_changed();
    crate::settings::update(&memory, |settings| {
        settings.profiles.retain(|profile| profile.id != NEVER);
        Ok(())
    })
    .unwrap();
    assert_eq!(kept_of(&memory).layers[WORK].workflow, own);
}

#[test]
fn a_changed_workflow_stays_where_only_the_hold_time_or_the_keyboard_library_changed() {
    let (memory, own) = work_changed();
    let body_of = |value: &Value| body(&Workflow::from_json(value).unwrap());
    let library = crate::settings::load(&memory).keyboard_implementation;
    let other = match library {
        KeyboardImplementation::HandyKeys => KeyboardImplementation::Tauri,
        _ => KeyboardImplementation::HandyKeys,
    };
    for change in [
        Box::new(|s: &mut AppSettings| s.hold_threshold_ms += 200) as Box<dyn Fn(&mut AppSettings)>,
        Box::new(move |s: &mut AppSettings| s.keyboard_implementation = other),
    ] {
        crate::settings::update(&memory, |settings| {
            change(settings);
            Ok(())
        })
        .unwrap();
        let settings = crate::settings::load(&memory);
        let now = layer(&settings, WORK).workflow.unwrap();
        assert_eq!(body_of(&now), body_of(&own));
        assert!(!note(&settings, WORK).lossless);
        assert!(made_from(
            &now,
            &sha_of(&settings, &layer(&settings, WORK), platform())
        ));
        assert_eq!(earlier_of(&memory, WORK), None);
    }
    // A change of what its lists do goes into it.
    another_mode_in_the_defaults(&memory);
    let settings = crate::settings::load(&memory);
    let now = layer(&settings, WORK).workflow.unwrap();
    assert!(!note(&settings, WORK).lossless);
    assert_ne!(body_of(&now), body_of(&own));
    assert_eq!(earlier_of(&memory, WORK), None);
}

#[test]
fn a_dictation_s_end_reads_its_entry_from_the_values_its_recording_kept() {
    // The end's entry changes while the recording runs: its "Append" text
    // and whether it post-processes. The recording kept the workflow of
    // the values it began with, and its end takes the entry from them.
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
    let began_values = layer(&settings, FOLLOWS);
    let began = std::sync::Arc::new(crate::workflow::make(
        &began_values,
        settings.hold_threshold_ms,
        platform(),
        settings.keyboard_implementation,
    ));
    let entry_id = crate::end_keys::resolve(&began_values, &choice, "start_key:start").id;
    let mut ends = layer(&settings, DEFAULT_PROFILE_ID).end_keys;
    let entry = ends.iter_mut().find(|e| e.id == entry_id).unwrap();
    let before = entry.clone();
    entry.append_text = "{Tab}".to_string();
    entry.post_processes = !entry.post_processes;
    crate::profile_layers::set_value(
        &mut settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(&ends).unwrap(),
    )
    .unwrap();
    settle(&mut settings, platform(), None);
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
    let followed = crate::workflow::Followed {
        layer: FOLLOWS.to_string(),
        kept: began.clone(),
        ended: None,
    };
    let kept = crate::dictation_snapshot::build_followed(inputs(&settings), Some(&followed));
    assert_eq!(kept.end.append_text, before.append_text);
    assert_eq!(kept.end.post_processes, before.post_processes);
    // Without a kept workflow of its profile: the entry as stored now.
    let other = crate::workflow::Followed {
        layer: WORK.to_string(),
        kept: began,
        ended: None,
    };
    let now = crate::dictation_snapshot::build_followed(inputs(&settings), Some(&other));
    assert_eq!(now.end.append_text, "{Tab}");
}
