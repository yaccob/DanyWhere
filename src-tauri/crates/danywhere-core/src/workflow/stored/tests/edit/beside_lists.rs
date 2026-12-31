//! A workflow a person changed in the diagram, which the lists can't say,
//! and then a change of the lists beside it: one that leaves what the lists
//! do leaves the workflow; any other goes into it (`drawn_stays` says what
//! of each), and the window hears of it (`workflow::planned`).

use super::*;
use crate::settings::PostProcessMode;
use crate::workflow::planned::{replaced_by, PlannedChange};
use crate::workflow::stored::ReplacedWorkflows;

const SECOND: &str = "end_1795307930035";

/// The settings with a second end (F6) in the defaults' lists.
fn with_a_second_end() -> MemoryFile {
    let memory = MemoryFile::holding(serde_json::to_value(three_profiles_before()).unwrap());
    let _ = crate::settings::load(&memory);
    crate::settings::update(&memory, |settings| {
        let mut ends = layer(settings, DEFAULT_PROFILE_ID).end_keys;
        let mut second = ends[0].clone();
        second.id = SECOND.to_string();
        second.name = String::new();
        second.shortcut = "f6".to_string();
        ends.push(second);
        crate::profile_layers::set_value(
            settings,
            &Scope::Defaults,
            "end_keys",
            serde_json::to_value(ends).unwrap(),
        )
    })
    .unwrap();
    memory
}

fn scope_of(id: &str) -> Scope {
    if id == DEFAULT_PROFILE_ID {
        Scope::Defaults
    } else {
        Scope::Profile { id: id.to_string() }
    }
}

/// The settings with the press end of layer `id` changed in the diagram to
/// F5, which its lists can't say.
fn changed_in(id: &str) -> MemoryFile {
    let memory = with_a_second_end();
    let end = press_end(&crate::settings::load(&memory), id);
    change_stored(
        &memory,
        id,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    );
    let before = crate::settings::load(&memory);
    assert!(!note(&before, id).lossless, "setup: the lists say it");
    assert_eq!(what_runs(&before, id).1, Source::Stored, "setup: it runs");
    memory
}

fn exits_on_f5(settings: &AppSettings, id: &str) -> usize {
    exits_on(settings, id, "f5").len()
}

/// Makes `then` beside the changed workflow of layer `id` and holds what
/// the layer runs after the next read against what it ran before.
fn stays_after(id: &str, then: impl Fn(&mut AppSettings) -> Result<(), String>) {
    let memory = changed_in(id);
    let before = crate::settings::load(&memory);
    let (ran, _) = what_runs(&before, id);
    crate::settings::update(&memory, |settings| then(settings)).expect("setup: refused");
    let after = crate::settings::load(&memory);
    let (runs_now, source) = what_runs(&after, id);
    assert_eq!(source, Source::Stored, "the lists' workflow runs in {id}");
    assert_eq!(
        crate::workflow::edit::bare(&runs_now.workflow),
        crate::workflow::edit::bare(&ran.workflow),
        "another workflow runs in {id}"
    );
    assert_eq!(earlier_of(&memory, id), None, "nothing was replaced");
}

/// Makes `then` beside the changed workflow of the defaults: it goes into
/// that, which stays the person's.
fn goes_into_it_after(then: impl Fn(&mut AppSettings) -> Result<(), String>) {
    let memory = changed_in(DEFAULT_PROFILE_ID);
    let before = crate::settings::load(&memory);
    crate::settings::update(&memory, |settings| then(settings)).expect("setup: refused");
    let after = crate::settings::load(&memory);
    let (_, source) = what_runs(&after, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    assert!(!note(&after, DEFAULT_PROFILE_ID).lossless);
    assert_ne!(
        of_layer(&after, DEFAULT_PROFILE_ID),
        of_layer(&before, DEFAULT_PROFILE_ID)
    );
    assert_eq!(
        exits_on_f5(&after, DEFAULT_PROFILE_ID),
        exits_on_f5(&before, DEFAULT_PROFILE_ID)
    );
    assert_eq!(earlier_of(&memory, DEFAULT_PROFILE_ID), None);
}

/// The end `entry` of layer `id` named by hand, as the box's field "Name"
/// stores it.
fn name_end(settings: &mut AppSettings, id: &str, entry: &str) -> Result<(), String> {
    let mut named = layer(settings, id)
        .end_keys
        .into_iter()
        .find(|end| end.id == entry)
        .unwrap();
    named.name = "Mail".to_string();
    crate::profile_layers::set_entry(
        settings,
        &scope_of(id),
        "end_keys",
        entry,
        serde_json::to_value(named).unwrap(),
    )
}

fn set_ends(
    settings: &mut AppSettings,
    change: impl Fn(&mut Vec<crate::end_keys::EndKey>),
) -> Result<(), String> {
    let mut ends = layer(settings, DEFAULT_PROFILE_ID).end_keys;
    change(&mut ends);
    crate::profile_layers::set_value(
        settings,
        &Scope::Defaults,
        "end_keys",
        serde_json::to_value(ends).unwrap(),
    )
}

#[test]
fn a_name_given_in_the_defaults_leaves_their_changed_workflow() {
    stays_after(DEFAULT_PROFILE_ID, |settings| {
        name_end(settings, DEFAULT_PROFILE_ID, SECOND)
    });
}

#[test]
fn a_name_given_in_a_profile_leaves_its_changed_workflow() {
    stays_after(FOLLOWS, |settings| name_end(settings, FOLLOWS, SECOND));
}

#[test]
fn a_name_given_in_the_defaults_leaves_a_profile_s_changed_workflow() {
    stays_after(FOLLOWS, |settings| {
        name_end(settings, DEFAULT_PROFILE_ID, SECOND)
    });
}

#[test]
fn the_order_of_the_ends_changed_leaves_the_changed_workflow() {
    stays_after(DEFAULT_PROFILE_ID, |settings| {
        set_ends(settings, |ends| ends.reverse())
    });
}

#[test]
fn an_end_added_to_the_list_goes_into_the_changed_workflow() {
    goes_into_it_after(|settings| {
        set_ends(settings, |ends| {
            let mut third = ends[0].clone();
            third.id = "end_1795307930036".to_string();
            third.name = String::new();
            third.shortcut = "f7".to_string();
            ends.push(third);
        })
    });
}

#[test]
fn an_end_taken_from_the_list_goes_from_the_changed_workflow() {
    goes_into_it_after(|settings| set_ends(settings, |ends| ends.retain(|end| end.id != SECOND)));
}

/// Another mode than the one layer `id` has, which allows post-processing
/// too.
fn other_mode(settings: &AppSettings, id: &str) -> PostProcessMode {
    match layer(settings, id).post_process_mode {
        PostProcessMode::Always => PostProcessMode::WithInstructionKey,
        _ => PostProcessMode::Always,
    }
}

fn mode_set(id: &str, mode: PostProcessMode) -> PlannedChange {
    PlannedChange::SetValue {
        scope: scope_of(id),
        field: "post_process_mode".to_string(),
        value: serde_json::to_value(mode).unwrap(),
    }
}

#[test]
fn another_mode_goes_into_the_changed_workflow() {
    goes_into_it_after(|settings| {
        let mode = other_mode(settings, DEFAULT_PROFILE_ID);
        crate::profile_layers::set_value(
            settings,
            &Scope::Defaults,
            "post_process_mode",
            serde_json::to_value(mode).unwrap(),
        )
    });
}

/// A name given in a profile that follows the defaults' changed workflow
/// makes the entry the profile's own: it goes on with that workflow, as a
/// copy of its own.
#[test]
fn a_name_given_in_a_profile_that_follows_a_changed_workflow_keeps_it_there() {
    let memory = changed_in(DEFAULT_PROFILE_ID);
    let before = crate::settings::load(&memory);
    assert!(exits_on_f5(&before, FOLLOWS) > 0, "setup: it follows");
    crate::settings::update(&memory, |settings| name_end(settings, FOLLOWS, SECOND)).unwrap();
    let after = crate::settings::load(&memory);
    let (runs_now, source) = what_runs(&after, FOLLOWS);
    assert_eq!(source, Source::Stored);
    assert_eq!(
        crate::workflow::edit::bare(&runs_now.workflow),
        crate::workflow::edit::bare(&what_runs(&before, FOLLOWS).0.workflow)
    );
}

/// The keys the lists have are renamed in a changed workflow that follows
/// them, the ones only it has stay.
#[test]
fn a_combination_renamed_in_the_defaults_is_renamed_in_a_profile_s_changed_workflow() {
    let memory = changed_in(FOLLOWS);
    let settings = crate::settings::load(&memory);
    let combo = start_combo(&settings, DEFAULT_PROFILE_ID);
    let renamed = renamed_on_its_main_key(&combo);
    change_stored(
        &memory,
        DEFAULT_PROFILE_ID,
        Edit::RenameKey {
            from: combo.clone(),
            to: renamed.clone(),
        },
    );
    let after = crate::settings::load(&memory);
    assert_eq!(what_runs(&after, FOLLOWS).1, Source::Stored);
    assert_eq!(start_combo(&after, FOLLOWS), renamed);
    assert!(exits_on(&after, FOLLOWS, &combo).is_empty());
    assert_eq!(
        exits_on_f5(&after, FOLLOWS),
        exits_on_f5(&settings, FOLLOWS)
    );
}

/// A combination the changed workflow gave another exit can't be taken
/// there: the profile stays with the keys it has.
#[test]
fn a_combination_renamed_to_one_a_changed_workflow_has_leaves_that_workflow() {
    let memory = changed_in(FOLLOWS);
    let settings = crate::settings::load(&memory);
    let combo = start_combo(&settings, DEFAULT_PROFILE_ID);
    change_stored(
        &memory,
        DEFAULT_PROFILE_ID,
        Edit::RenameKey {
            from: combo.clone(),
            to: "f5".to_string(),
        },
    );
    let after = crate::settings::load(&memory);
    assert_eq!(what_runs(&after, FOLLOWS).1, Source::Stored);
    assert_eq!(start_combo(&after, FOLLOWS), combo);
}

// ---- what the window asks before --------------------------------------------

/// The layers whose changed workflow the change goes into, where it neither
/// replaces one nor is refused.
fn layers_of(replaced: &ReplacedWorkflows) -> Vec<&str> {
    assert!(replaced.is_empty(), "{replaced:?}");
    replaced.carried.iter().map(String::as_str).collect()
}

/// A planned change goes into what it then goes into, layer by layer: the
/// defaults' and that of a profile that follows their lists; a name and a
/// layer without a changed workflow say nothing.
#[test]
fn a_planned_change_names_each_layer_whose_changed_workflow_it_goes_into() {
    let of = |id: &str, planned: PlannedChange| {
        let settings = crate::settings::load(&changed_in(id));
        replaced_by(&settings, None, &[planned], platform())
    };
    let settings = crate::settings::load(&with_a_second_end());
    let mode = other_mode(&settings, DEFAULT_PROFILE_ID);
    let default = DEFAULT_PROFILE_ID;
    assert!(layers_of(&replaced_by(
        &settings,
        None,
        &[mode_set(default, mode)],
        platform()
    ))
    .is_empty());
    assert_eq!(layers_of(&of(default, mode_set(default, mode))), [default]);
    assert_eq!(layers_of(&of(FOLLOWS, mode_set(default, mode))), [FOLLOWS]);
    assert_eq!(layers_of(&of(FOLLOWS, mode_set(FOLLOWS, mode))), [FOLLOWS]);
    // A profile that follows the defaults' changed workflow leaves it.
    assert_eq!(layers_of(&of(default, mode_set(FOLLOWS, mode))), [FOLLOWS]);

    let named = |id: &str| {
        let mut end = layer(&settings, id).end_keys.pop().unwrap();
        end.name = "Mail".to_string();
        PlannedChange::SetEntry {
            scope: scope_of(id),
            field: "end_keys".to_string(),
            entry_id: end.id.clone(),
            entry: serde_json::to_value(end).unwrap(),
        }
    };
    assert!(layers_of(&of(default, named(default))).is_empty());
    assert!(layers_of(&of(FOLLOWS, named(FOLLOWS))).is_empty());
    assert!(layers_of(&of(FOLLOWS, named(default))).is_empty());
    assert!(layers_of(&of(default, named(FOLLOWS))).is_empty());
}

/// The page asks about its own layer's starting picture itself; a profile's
/// changed workflow that can't take the defaults' keys keeps its own.
#[test]
fn the_defaults_starting_picture_names_a_profile_whose_changed_workflow_keeps_its_keys() {
    let start_over = || PlannedChange::StartOver {
        scope: Scope::Defaults,
    };
    let settings = crate::settings::load(&changed_in(FOLLOWS));
    let replaced = replaced_by(&settings, None, &[start_over()], platform());
    assert!(replaced.is_empty(), "{replaced:?}");
    assert_eq!(replaced.holds, [FOLLOWS]);
    let settings = crate::settings::load(&changed_in(DEFAULT_PROFILE_ID));
    let replaced = replaced_by(&settings, None, &[start_over()], platform());
    assert!(layers_of(&replaced).is_empty());
}

/// The starting picture of the defaults makes nothing anew in a profile.
#[test]
fn the_defaults_starting_picture_leaves_a_coupled_profile_s_changed_workflow() {
    let factory = three_profiles_before().default_values.unwrap();
    // The defaults' second end is the profile's too, until the starting
    // picture takes it away.
    let memory = changed_in(WORK);
    let own = exits_on_f5(&crate::settings::load(&memory), WORK);
    let has_it = |settings: &AppSettings| {
        let ends = layer(settings, WORK).end_keys;
        ends.iter().any(|end| end.id == SECOND)
    };
    assert!(has_it(&crate::settings::load(&memory)));
    crate::settings::update(&memory, |settings| {
        start_over(settings, DEFAULT_PROFILE_ID, &factory, platform()).map_err(|r| r.code)
    })
    .unwrap();
    let settings = crate::settings::load(&memory);
    assert!(!has_it(&settings));
    assert!(!note(&settings, WORK).lossless);
    assert_eq!(what_runs(&settings, WORK).1, Source::Stored);
    assert_eq!(exits_on_f5(&settings, WORK), own);
    assert_eq!(earlier_of(&memory, WORK), None);
}

/// The end F6 taken from the lists of the defaults.
fn second_end_gone(settings: &AppSettings) -> PlannedChange {
    let mut ends = layer(settings, DEFAULT_PROFILE_ID).end_keys;
    let had = ends.len();
    ends.retain(|end| end.id != SECOND);
    assert_eq!(ends.len(), had - 1, "setup: the lists have it");
    PlannedChange::SetValue {
        scope: Scope::Defaults,
        field: "end_keys".to_string(),
        value: serde_json::to_value(ends).unwrap(),
    }
}

/// How many boxes a change of the lists changes in a drawing is said before it
/// is made: as many as are gone once it is stored, those of the end and those
/// out of the states only they led to.
#[test]
fn an_end_taken_from_the_lists_says_how_many_boxes_go_with_it() {
    let default = DEFAULT_PROFILE_ID;
    let memory = changed_in(default);
    let settings = crate::settings::load(&memory);
    let mut without = workflow_of(&layer(&settings, default));
    let boxes = without.exits.clone().into_iter();
    let boxes: Vec<_> = boxes.filter(|exit| exit.on != On::Command).collect();
    let on_f6 =
        |exit: &crate::workflow::Exit| exit.on == On::Press && exit.keys.as_deref() == Some("f6");
    without.exits.retain(|exit| !on_f6(exit));
    let reached = crate::workflow::phases_of(&without);
    let goes = |exit: &&crate::workflow::Exit| on_f6(exit) || reached.get(&exit.from).is_none();
    let expected: Vec<&String> = boxes.iter().filter(goes).map(|exit| &exit.id).collect();
    let ends = boxes.iter().filter(|exit| on_f6(exit)).count();
    assert!(
        0 < ends && ends < expected.len(),
        "setup: more than its ends"
    );
    let gone = second_end_gone(&settings);
    let replaced = replaced_by(&settings, None, std::slice::from_ref(&gone), platform());
    assert_eq!(layers_of(&replaced), [default]);

    let PlannedChange::SetValue { field, value, .. } = gone else {
        unreachable!()
    };
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::set_value(settings, &Scope::Defaults, &field, value)
    })
    .unwrap();
    let ids = |settings: &AppSettings| -> Vec<String> {
        let exits = workflow_of(&layer(settings, default)).exits;
        let boxes = exits.into_iter().filter(|exit| exit.on != On::Command);
        boxes.map(|exit| exit.id).collect()
    };
    let (was, is) = (ids(&settings), ids(&crate::settings::load(&memory)));
    let away: Vec<&String> = was.iter().filter(|id| !is.contains(id)).collect();
    assert_eq!(away, expected);
    let [boxes] = &replaced.boxes[..] else {
        panic!("{:?}", replaced.boxes);
    };
    assert_eq!(boxes.layer, default);
    assert_eq!((boxes.changed, boxes.gone), (0, away.len() as u32));
    let added = is.iter().filter(|id| !was.contains(id)).count() as u32;
    assert_eq!(boxes.added, added);
}

#[test]
fn another_mode_says_how_many_boxes_do_something_else_then() {
    for id in [DEFAULT_PROFILE_ID, FOLLOWS] {
        let settings = crate::settings::load(&changed_in(id));
        let mode = other_mode(&settings, id);
        let replaced = replaced_by(&settings, None, &[mode_set(id, mode)], platform());
        assert!(replaced.carried.iter().any(|layer| layer == id));
        let boxes = replaced.boxes.iter().find(|boxes| boxes.layer == id);
        let boxes = boxes.unwrap_or_else(|| panic!("{:?}", replaced.boxes));
        assert!(boxes.changed > 0, "{boxes:?}");
        assert_eq!((boxes.added, boxes.gone), (0, 0));
    }
}

/// Whose boxes the person took away before goes from the lists alone.
#[test]
fn an_end_without_a_box_in_the_drawing_says_nothing_of_boxes() {
    let memory = changed_in(DEFAULT_PROFILE_ID);
    let settings = crate::settings::load(&memory);
    let edits = exits_on(&settings, DEFAULT_PROFILE_ID, "f6")
        .into_iter()
        .map(|exit| Edit::RemoveExit { exit })
        .collect();
    change_stored(&memory, DEFAULT_PROFILE_ID, Edit::Several { edits });
    let settings = crate::settings::load(&memory);
    let replaced = replaced_by(&settings, None, &[second_end_gone(&settings)], platform());
    assert!(replaced.is_empty(), "{replaced:?}");
    assert_eq!(replaced.boxes, []);
}

/// Taking an end away in the defaults' diagram takes it from the lists a
/// profile's changed workflow stands beside.
#[test]
fn an_end_removed_in_the_defaults_diagram_names_a_profile_whose_changed_workflow_takes_it() {
    let settings = crate::settings::load(&changed_in(FOLLOWS));
    let edits = exits_on(&settings, DEFAULT_PROFILE_ID, "f6")
        .into_iter()
        .map(|exit| Edit::RemoveExit { exit })
        .collect();
    let edit = serde_json::to_value(Edit::Several { edits }).unwrap();
    let planned = PlannedChange::EditWorkflow {
        scope: Scope::Defaults,
        edit,
    };
    let replaced = replaced_by(&settings, None, &[planned], platform());
    assert_eq!(layers_of(&replaced), [FOLLOWS]);
}

/// Values reset in a profile: its mode concerns its changed workflow
/// where the defaults' is another, and a value beside the workflow doesn't.
#[test]
fn a_reset_in_a_profile_names_it_only_where_its_changed_workflow_takes_it() {
    let memory = with_a_second_end();
    let settings = crate::settings::load(&memory);
    let mode = other_mode(&settings, FOLLOWS);
    crate::settings::update(&memory, |settings| {
        let mode = serde_json::to_value(mode).unwrap();
        crate::profile_layers::set_value(settings, &scope_of(FOLLOWS), "post_process_mode", mode)
    })
    .unwrap();
    let end = press_end(&crate::settings::load(&memory), FOLLOWS);
    change_stored(
        &memory,
        FOLLOWS,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    );
    let settings = crate::settings::load(&memory);
    let reset = |fields: &[&str]| {
        let planned = PlannedChange::ResetValues {
            id: FOLLOWS.to_string(),
            fields: fields.iter().map(|field| field.to_string()).collect(),
        };
        replaced_by(&settings, None, &[planned], platform())
    };
    // The defaults never post-process, and the drawing goes on to a spoken
    // instruction.
    assert_eq!(reset(&["post_process_mode"]).blocked, [FOLLOWS]);
    assert!(layers_of(&reset(&["paste_method"])).is_empty());
}

/// What a planned change hands out brings the changed workflow and the mode
/// back, in the layer the mode was switched in and in a profile whose
/// changed workflow followed the defaults'.
#[test]
fn a_changed_workflow_comes_back_with_the_mode_it_stood_beside() {
    let default = DEFAULT_PROFILE_ID;
    for (id, switched) in [(default, default), (FOLLOWS, FOLLOWS), (FOLLOWS, default)] {
        let memory = changed_in(id);
        let before = crate::settings::load(&memory);
        let mode = other_mode(&before, switched);
        let replaced = replaced_by(&before, None, &[mode_set(switched, mode)], platform());
        crate::settings::update(&memory, |settings| {
            let mode = serde_json::to_value(mode).unwrap();
            let scope = scope_of(switched);
            crate::profile_layers::set_value(settings, &scope, "post_process_mode", mode)
        })
        .unwrap();
        assert_ne!(
            of_layer(&crate::settings::load(&memory), id),
            of_layer(&before, id)
        );
        crate::settings::update(&memory, |settings| {
            crate::workflow::page::undo_template(settings, &replaced.undo)
        })
        .unwrap();
        let after = crate::settings::load(&memory);
        assert_eq!(of_layer(&after, id), of_layer(&before, id), "{id}");
        for layer_id in [id, switched] {
            assert_eq!(
                layer(&after, layer_id).post_process_mode,
                layer(&before, layer_id).post_process_mode
            );
        }
        assert_eq!(what_runs(&after, id).1, Source::Stored);
    }
}

/// The mode held as a profile's own is the one it had: the profile goes on
/// with the defaults' changed workflow it followed.
#[test]
fn a_mode_held_in_a_profile_that_follows_a_changed_workflow_keeps_it_there() {
    let memory = changed_in(DEFAULT_PROFILE_ID);
    let before = crate::settings::load(&memory);
    crate::settings::update(&memory, |settings| {
        crate::profile_layers::hold_value(settings, FOLLOWS, "post_process_mode")
    })
    .unwrap();
    let after = crate::settings::load(&memory);
    assert_eq!(what_runs(&after, FOLLOWS).1, Source::Stored);
    assert_eq!(exits_on_f5(&after, FOLLOWS), exits_on_f5(&before, FOLLOWS));
}

/// Post-processing set up without anybody to ask leaves defaults that
/// never post-process as they are where another mode would go into their
/// changed workflow.
#[test]
fn a_setup_nobody_asked_for_leaves_a_changed_workflow_and_its_mode() {
    let memory = with_a_second_end();
    crate::settings::update(&memory, |settings| {
        let never = serde_json::to_value(PostProcessMode::Never).unwrap();
        crate::profile_layers::set_value(settings, &Scope::Defaults, "post_process_mode", never)
    })
    .unwrap();
    let unchanged = crate::settings::load(&memory);
    let end = press_end(&unchanged, DEFAULT_PROFILE_ID);
    change_stored(
        &memory,
        DEFAULT_PROFILE_ID,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    );
    let changed = crate::settings::load(&memory);
    let mode_after = |settings: &AppSettings| {
        let mut settings = settings.clone();
        crate::post_process_setup::make_usable_unasked(&mut settings).unwrap();
        layer(&settings, DEFAULT_PROFILE_ID).post_process_mode
    };
    assert_eq!(mode_after(&changed), PostProcessMode::Never);
    assert_eq!(mode_after(&unchanged), PostProcessMode::WithInstructionKey);
    crate::settings::update(&memory, |settings| {
        crate::post_process_setup::make_usable_unasked(settings)
    })
    .unwrap();
    let after = crate::settings::load(&memory);
    assert_eq!(
        of_layer(&after, DEFAULT_PROFILE_ID),
        of_layer(&changed, DEFAULT_PROFILE_ID)
    );
    let set_up = replaced_by(
        &changed,
        None,
        &[PlannedChange::SetUpPostProcessing],
        platform(),
    );
    assert_eq!(layers_of(&set_up), [DEFAULT_PROFILE_ID]);
}

#[test]
fn a_key_taken_away_names_the_changed_workflow_it_goes_into_where_it_stays_ready() {
    use crate::post_process_setup::SetupChoice;
    // The defaults never post-process, and their workflow was changed.
    let memory = with_a_second_end();
    crate::settings::update(&memory, |settings| {
        settings.post_process_mode = PostProcessMode::Never;
        settings
            .post_process_models
            .insert("custom".to_string(), "a-model".to_string());
        Ok(())
    })
    .unwrap();
    let end = press_end(&crate::settings::load(&memory), DEFAULT_PROFILE_ID);
    change_stored(
        &memory,
        DEFAULT_PROFILE_ID,
        Edit::SetEvent {
            exit: end.id,
            on: On::Press,
            keys: Some("f5".to_string()),
        },
    );
    let settings = crate::settings::load(&memory);
    let taking_away = |provider: &str| {
        let choice = SetupChoice {
            provider_id: provider.to_string(),
            model: None,
            api_key: Some(String::new()),
            effort: None,
        };
        replaced_by(
            &settings,
            None,
            &[PlannedChange::ApplyPostProcessChoice { choice }],
            platform(),
        )
    };
    // A server of one's own needs no key: post-processing is ready without
    // it, and the defaults would do it on request from then on.
    assert_eq!(layers_of(&taking_away("custom")), [DEFAULT_PROFILE_ID]);
    // One that needs its key isn't ready then: nothing changes there.
    assert!(layers_of(&taking_away("openai")).is_empty());
}

#[test]
fn a_switch_to_a_profile_and_back_leaves_the_changed_workflows() {
    for id in [DEFAULT_PROFILE_ID, FOLLOWS] {
        stays_after(id, |settings| {
            crate::profiles::switch_to(settings, WORK, false)?;
            crate::profiles::switch_to(settings, FOLLOWS, false)?;
            crate::profiles::switch_to(settings, DEFAULT_PROFILE_ID, false).map(|_| ())
        });
    }
}

/// `memory` with the second end of the defaults' lists as `change` leaves it.
fn change_second(memory: &MemoryFile, change: impl Fn(&mut Vec<crate::end_keys::EndKey>)) -> bool {
    crate::settings::update(memory, |settings| {
        let mut ends = layer(settings, DEFAULT_PROFILE_ID).end_keys;
        change(&mut ends);
        let ends = serde_json::to_value(ends).unwrap();
        crate::profile_layers::set_value(settings, &Scope::Defaults, "end_keys", ends)
    })
    .is_ok()
}

/// The keys of the defaults' exits that have `one` among several.
fn lists_with(memory: &MemoryFile, one: &str) -> Vec<Vec<String>> {
    let settings = crate::settings::load(memory);
    let exits = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID)).exits;
    let keys = exits
        .iter()
        .map(|exit| exit.keys_as(str::to_string))
        .filter(|keys| keys.len() > 1 && keys.iter().any(|keys| keys == one));
    keys.collect()
}

/// The end the lists have on F6 gets F5 as well in the diagram. The lists know
/// one key for it: another one there takes F6's place and leaves F5.
#[test]
fn a_key_added_to_an_end_stays_when_the_lists_change_theirs() {
    let memory = with_a_second_end();
    let settings = crate::settings::load(&memory);
    let runs = what_runs(&settings, DEFAULT_PROFILE_ID).0.workflow;
    let ends = exits_on(&settings, DEFAULT_PROFILE_ID, "f6");
    let press = runs
        .exits
        .iter()
        .find(|exit| exit.on == On::Press && !exit.steps.is_empty() && ends.contains(&exit.id));
    let edit = Edit::SetKeys {
        exit: Some(press.expect("the press").id.clone()),
        keys: vec!["f6".to_string(), "f5".to_string()],
    };
    change_stored(&memory, DEFAULT_PROFILE_ID, edit);
    let both = || vec!["f5".to_string(), "f6".to_string()];
    assert_eq!(lists_with(&memory, "f5"), [both()]);

    assert!(change_second(&memory, |ends| {
        let second = ends.iter_mut().find(|end| end.id == SECOND);
        second.unwrap().shortcut = "f7".to_string();
    }));
    let moved = lists_with(&memory, "f5");
    assert_eq!(moved, [vec!["f5".to_string(), "f7".to_string()]]);
}
