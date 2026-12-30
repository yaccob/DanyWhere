//! What somebody changed after a change of the page, in any layer its undo
//! writes to: the undo is turned down as a whole then, and nothing goes. A
//! state brought back leaves the switch of the names' check as it is.

use super::*;
use crate::workflow::model::Action;

const SECOND: &str = "profile_1795300000002";

/// Defaults with a workflow changed by hand, and `profiles` with "Always"
/// and such a workflow of their own.
fn with_changed(profiles: &[&str]) -> MemoryFile {
    let memory = with_second_end();
    if profiles.contains(&SECOND) {
        add_profile(&memory, SECOND);
    }
    hold_ms(&memory, &Scope::Defaults, 500);
    for id in profiles {
        choose(&memory, id, "always");
        hold_ms(&memory, &scope_of(id), 700);
    }
    memory
}

fn add_profile(memory: &MemoryFile, id: &str) {
    crate::settings::update(memory, |settings| {
        let millis = id.trim_start_matches("profile_").parse().unwrap();
        let made = crate::profiles::duplicate(settings, DEFAULT_PROFILE_ID, "Another", millis)?;
        assert_eq!(made.id, id);
        Ok(())
    })
    .unwrap();
}

fn all_of(memory: &MemoryFile) -> Value {
    json!(crate::settings::load(memory))
}

/// What the window keeps as the undo of `changed` in layer `id`: in the
/// defaults, after its question, what brings back every layer that names.
fn undo_of(memory: &MemoryFile, id: &str, changed: Changed) -> (Value, Vec<String>) {
    let scope = scope_of(id);
    let planned = match changed {
        Changed::Key => PlannedChange::EditWorkflow {
            scope: scope.clone(),
            edit: renamed("f6", "f9"),
        },
        Changed::KeyThenHoldTime => PlannedChange::EditWorkflow {
            scope: scope.clone(),
            edit: json!({ "op": "set_hold_ms", "ms": 600 }),
        },
        Changed::Template | Changed::PreviousState => PlannedChange::ApplyTemplate {
            scope: scope.clone(),
            template: Template::SeparateKeys,
        },
    };
    let kept = crate::settings::kept_workflows(memory);
    let settings = crate::settings::load(memory);
    let replaced = replaced_by(&settings, kept.as_ref(), &[planned], platform());
    let own = change(memory, id, changed);
    // `bringsBack` of the window.
    let into = [&replaced.carried, &replaced.holds];
    let asked = !(replaced.layers.is_empty() && replaced.follows.is_empty())
        || into.iter().any(|layers| !layers.is_empty());
    let mut layers = vec![id.to_string()];
    if id == DEFAULT_PROFILE_ID && asked && changed != Changed::PreviousState {
        let all = [replaced.layers, replaced.carried, replaced.holds].concat();
        layers.extend(all.into_iter().filter(|layer| layer != id));
        return (json!(replaced.undo), layers);
    }
    (own, layers)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Since {
    Choice,
    ChoiceReset,
    Key,
    Box,
    HoldTime,
    NamesCheck,
    EndInTheList,
    ProfileGone,
}

const SINCE: [Since; 8] = [
    Since::Choice,
    Since::ChoiceReset,
    Since::Key,
    Since::Box,
    Since::HoldTime,
    Since::NamesCheck,
    Since::EndInTheList,
    Since::ProfileGone,
];

fn checks_names(memory: &MemoryFile, id: &str) -> bool {
    let values = values_of(&crate::settings::load(memory), &scope_of(id));
    values.unwrap().word_list_llm_check
}

fn check_names(memory: &MemoryFile, id: &str, on: bool) {
    crate::settings::update(memory, |settings| {
        let field = "word_list_llm_check";
        crate::profile_layers::set_value(settings, &scope_of(id), field, on.into())
    })
    .unwrap();
}

/// Changes `what` in layer `id`; false where it changed nothing there.
fn change_since(memory: &MemoryFile, id: &str, what: Since) -> bool {
    let scope = scope_of(id);
    let before = all_of(memory);
    let in_a_profile = id != DEFAULT_PROFILE_ID;
    let end = || end_in(memory, &scope);
    match what {
        Since::Choice => {
            let now = mode_in(memory, id);
            let mut others = MODES.into_iter().filter(|mode| *mode != now);
            assert!(others.any(|mode| choice_taken(memory, id, mode).is_some()));
        }
        Since::ChoiceReset if in_a_profile => {
            // Not made where the drawing can't take the defaults' choice.
            let done = crate::settings::update(memory, |settings| {
                crate::profile_layers::reset_values(settings, id, &[MODE.to_string()])
            });
            let stays = |code: String| code.starts_with(crate::workflow::stored::STAYS);
            assert!(done.err().is_none_or(stays));
        }
        Since::Key => {
            edited(memory, &scope, key_of(&end(), "f11"));
        }
        Since::Box => {
            let end = end();
            let typed = !end.steps.to_string().contains("send_key");
            let steps = steps_with_key(&end.steps, typed);
            let edit = json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps });
            edited(memory, &scope, edit);
        }
        Since::HoldTime => {
            hold_ms(memory, &scope, 900);
        }
        Since::NamesCheck => check_names(memory, id, !checks_names(memory, id)),
        Since::EndInTheList => end_in_the_list(memory, &scope, "end_since", "f10"),
        Since::ProfileGone if in_a_profile => {
            crate::settings::update(memory, |settings| {
                settings.profiles.retain(|profile| profile.id != id);
                Ok(())
            })
            .unwrap();
        }
        Since::ChoiceReset | Since::ProfileGone => {}
    }
    all_of(memory) != before
}

/// Everything an undo writes over is in what it notes, each changed alone
/// here, and one thing changed in one layer turns the whole undo down. One
/// case for each place that notes it: a change of one box, a template and a
/// state brought back in a profile, and in the defaults what brings back
/// every layer the question named, the first and the last of them.
#[test]
fn an_undo_is_turned_down_as_a_whole_once_one_thing_it_writes_over_changed() {
    let all = DEFAULT_PROFILE_ID;
    let cases = [
        // A box of a profile: its workflow goes back, with the choice and the
        // names' check it was drawn beside.
        (
            &[PROFILE][..],
            PROFILE,
            Changed::Key,
            &[
                (PROFILE, Since::Key),
                (PROFILE, Since::HoldTime),
                (PROFILE, Since::Choice),
                (PROFILE, Since::NamesCheck),
                (PROFILE, Since::ProfileGone),
            ][..],
        ),
        // One that followed the defaults until the change.
        (&[], PROFILE, Changed::Key, &[(PROFILE, Since::Choice)]),
        // And the four lists where they go back with it.
        (
            &[PROFILE],
            PROFILE,
            Changed::Template,
            &[(PROFILE, Since::EndInTheList)],
        ),
        (
            &[PROFILE],
            PROFILE,
            Changed::PreviousState,
            &[(PROFILE, Since::Box)],
        ),
        // Every layer of the question's undo. By a profile's choice dictations
        // went to a language model again (03d87b40f).
        (
            &[PROFILE, SECOND],
            all,
            Changed::Template,
            &[
                (all, Since::EndInTheList),
                (PROFILE, Since::Choice),
                (SECOND, Since::NamesCheck),
                (SECOND, Since::ProfileGone),
            ],
        ),
    ];
    let changed_since = Err(crate::workflow::stored::since::CHANGED_SINCE.to_string());
    for (profiles, id, changed, since) in cases {
        let made = with_changed(profiles);
        let (undo, layers) = undo_of(&made, id, changed);
        for (layer, what) in since {
            let case = format!("{changed:?} in {id}, {what:?} in {layer}");
            assert!(layers.iter().any(|one| one == layer), "{case}: {layers:?}");
            let memory = copy_of(&made);
            assert!(change_since(&memory, layer, *what), "{case}: no change");
            let before = all_of(&memory);
            assert_eq!(undone(&memory, id, &undo), changed_since, "{case}");
            assert_eq!(all_of(&memory), before, "{case}");
        }
    }
}

/// A profile the undo doesn't write to, but whose lists follow the
/// defaults': it was no part of the question, since it had nothing then.
#[test]
fn an_undo_in_the_defaults_never_replaces_what_a_profile_got_since() {
    let mut lost = Vec::new();
    for changed in [Changed::Template, Changed::PreviousState] {
        for made_since in [true, false] {
            for what in [Since::HoldTime, Since::Box, Since::Key, Since::Choice] {
                let memory = with_second_end();
                let (undo, _) = undo_of(&memory, DEFAULT_PROFILE_ID, changed);
                let id = if made_since { SECOND } else { PROFILE };
                if made_since {
                    add_profile(&memory, id);
                }
                assert!(change_since(&memory, id, what));
                let own = [
                    json!(mode_in(&memory, id)),
                    workflow_in(&memory, &scope_of(id)),
                ];
                let done = undone(&memory, DEFAULT_PROFILE_ID, &undo);
                let now = workflow_in(&memory, &scope_of(id));
                let stays = what == Since::Choice || same(&now, &own[1]);
                if json!(mode_in(&memory, id)) != own[0] || !stays {
                    lost.push(format!(
                        "{changed:?}, {what:?}, made since {made_since}: {done:?}"
                    ));
                }
            }
        }
    }
    assert!(lost.is_empty(), "{}:\n{}", lost.len(), lost.join("\n"));
}

/// What nobody loses anything by doesn't stand in an undo's way.
#[test]
fn an_undo_goes_through_beside_a_name_and_changes_of_layers_it_leaves_alone() {
    for changed in [Changed::Key, Changed::KeyThenHoldTime] {
        for id in LAYERS {
            let memory = with_second_end();
            let before = workflow_in(&memory, &scope_of(id));
            let undo = change(&memory, id, changed);
            named(&memory, &scope_of(id), "Send");
            add_profile(&memory, SECOND);
            choose(&memory, SECOND, "never");
            hold_ms(&memory, &scope_of(SECOND), 900);
            let done = undone(&memory, id, &undo);
            done.unwrap_or_else(|code| panic!("{changed:?} in {id}: {code}"));
            assert_eq!(name_of(&memory, &scope_of(id)), "Send", "{changed:?}, {id}");
            if changed == Changed::Key {
                assert!(same(&workflow_in(&memory, &scope_of(id)), &before));
            }
        }
    }
    // A new profile follows the defaults, before and after.
    let memory = with_changed(&[PROFILE]);
    let (undo, _) = undo_of(&memory, DEFAULT_PROFILE_ID, Changed::Template);
    add_profile(&memory, SECOND);
    undone(&memory, DEFAULT_PROFILE_ID, &undo).unwrap();
    assert_eq!(mode_in(&memory, PROFILE), "always");
    assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700);
    assert_eq!(page_of(&memory, &scope_of(SECOND)).hold_ms, 500);
}

/// Another read of the settings, and changes of all an undo doesn't write,
/// at once: each of them would hold it up by itself. One case for each place
/// that notes what the undo writes over, and one in a profile that had
/// nothing of its own.
#[test]
fn an_undo_goes_through_after_a_new_start_and_beside_other_settings() {
    let beside = |settings: &mut AppSettings| {
        settings.autostart_enabled = !settings.autostart_enabled;
        let field = "selected_language";
        crate::profile_layers::set_value(settings, &Scope::Defaults, field, json!("de"))?;
        crate::profile_layers::set_value(settings, &profile_scope(), field, json!("fr"))?;
        crate::profiles::switch_to(settings, PROFILE, false)?;
        crate::profiles::duplicate(settings, DEFAULT_PROFILE_ID, "New", 1795300000009).map(|_| ())
    };
    for (profiles, id, changed) in [
        (&[][..], PROFILE, Changed::Key),
        (&[PROFILE], PROFILE, Changed::Key),
        (&[PROFILE], PROFILE, Changed::Template),
        (&[PROFILE], PROFILE, Changed::PreviousState),
        (&[PROFILE], DEFAULT_PROFILE_ID, Changed::Template),
    ] {
        let case = format!("{changed:?} in {id} of {profiles:?}");
        let memory = with_changed(profiles);
        let stands = |memory: &MemoryFile| {
            LAYERS.map(|id| {
                let workflow = workflow_in(memory, &scope_of(id));
                (mode_in(memory, id), checks_names(memory, id), workflow)
            })
        };
        let before = stands(&memory);
        let (undo, _) = undo_of(&memory, id, changed);
        let memory = restarted(&memory);
        crate::settings::update(&memory, beside).unwrap();
        let memory = restarted(&memory);
        undone(&memory, id, &undo).unwrap_or_else(|code| panic!("{case}: {code}"));
        if changed == Changed::PreviousState {
            continue;
        }
        for (was, is) in before.iter().zip(&stands(&memory)) {
            assert_eq!((&was.0, was.1), (&is.0, is.1), "{case}");
            assert!(same(&was.2, &is.2), "{case}");
        }
    }
}

/// Every undo of a row of changes, the last first, as the button does it.
#[test]
fn a_row_of_undos_goes_back_step_by_step_in_every_layer() {
    let rows = [
        [Changed::Key, Changed::KeyThenHoldTime, Changed::Template],
        [Changed::Template, Changed::PreviousState, Changed::Template],
        [Changed::Key, Changed::Template, Changed::PreviousState],
    ];
    for profiles in [&[][..], &[PROFILE], &[PROFILE, SECOND]] {
        for id in [DEFAULT_PROFILE_ID, PROFILE] {
            for row in rows {
                let memory = with_changed(profiles);
                let stands = || -> Vec<(String, Value, bool)> {
                    let ids = std::iter::once(DEFAULT_PROFILE_ID).chain(profiles.iter().copied());
                    ids.map(|id| {
                        let workflow = workflow_in(&memory, &scope_of(id));
                        (mode_in(&memory, id), workflow, checks_names(&memory, id))
                    })
                    .collect()
                };
                let mut undos = Vec::new();
                for (nr, changed) in row.into_iter().enumerate() {
                    // The key of the row's first change is there once.
                    let changed = match changed {
                        Changed::KeyThenHoldTime => {
                            let before = stands();
                            let undo = hold_ms(&memory, &scope_of(id), 600).undo;
                            undos.push((before, undo.unwrap()));
                            continue;
                        }
                        Changed::PreviousState => {
                            let before = stands();
                            undos.push((before, brought_back(&memory, &scope_of(id)).unwrap()));
                            continue;
                        }
                        changed => changed,
                    };
                    let before = stands();
                    let (undo, _) = undo_of(&memory, id, changed);
                    assert!(!undo.is_null(), "{nr}");
                    undos.push((before, undo));
                }
                for (before, undo) in undos.iter().rev() {
                    let case = format!("{row:?} in {id} beside {}", profiles.len());
                    undone(&memory, id, undo).unwrap_or_else(|code| panic!("{case}: {code}"));
                    // A state brought back in the defaults without the
                    // question's undo leaves the profiles it replaced.
                    let own = usize::from(id != DEFAULT_PROFILE_ID && !profiles.is_empty());
                    let (is, was) = (&stands()[own], &before[own]);
                    assert_eq!((&is.0, is.2), (&was.0, was.2), "{case}");
                    assert!(same(&is.1, &was.1), "{case}");
                }
            }
        }
    }
}

fn check_steps(memory: &MemoryFile, id: &str) -> usize {
    let workflow = workflow_in(memory, &scope_of(id)).to_string();
    workflow
        .matches(&format!("\"{}\"", Action::CheckNames.name()))
        .count()
}

/// The names' check asks a language model.
#[test]
fn a_state_brought_back_leaves_the_names_check_as_it_is() {
    let (mut turned, mut played) = (Vec::new(), 0);
    for (id, switched_in) in [
        (DEFAULT_PROFILE_ID, DEFAULT_PROFILE_ID),
        (PROFILE, PROFILE),
        (PROFILE, DEFAULT_PROFILE_ID),
    ] {
        for now in [false, true] {
            for (changed_before, first) in [(false, true), (false, false), (true, true)] {
                let memory = with_second_end();
                check_names(&memory, switched_in, !now);
                if changed_before {
                    hold_ms(&memory, &scope_of(id), 500);
                }
                let state_hold = page_of(&memory, &scope_of(id)).hold_ms;
                if first {
                    hold_ms(&memory, &scope_of(id), 700);
                    check_names(&memory, switched_in, now);
                } else {
                    check_names(&memory, switched_in, now);
                    hold_ms(&memory, &scope_of(id), 700);
                }
                let own = |memory: &MemoryFile| {
                    let settings = crate::settings::load(memory);
                    let mut of = settings.profiles.iter();
                    let profile = of.find(|profile| profile.id == id);
                    profile.is_some_and(|profile| profile.own.contains("word_list_llm_check"))
                };
                let was_own = own(&memory);
                let undo = brought_back(&memory, &scope_of(id)).unwrap();
                played += 1;
                let case = format!(
                    "{id}, {now} in {switched_in}, changed before {changed_before}, hold first {first}"
                );
                let back = page_of(&memory, &scope_of(id)).hold_ms;
                assert_eq!(back, state_hold, "{case}");
                let steps = check_steps(&memory, id);
                let is = (checks_names(&memory, id), own(&memory), steps > 0);
                if is != (now, was_own, now) {
                    turned.push(format!("{case}: {is:?}, {steps} steps"));
                }
                // The next change stored and a new start leave it there.
                let stored = workflow_in(&memory, &scope_of(id));
                crate::settings::update(&memory, |settings| {
                    settings.autostart_enabled = !settings.autostart_enabled;
                    Ok(())
                })
                .unwrap();
                let later = restarted(&memory);
                assert_eq!(workflow_in(&later, &scope_of(id)), stored, "{case}");
                assert!(page_of(&later, &scope_of(id)).runs, "{case}");
                undone(&memory, id, &undo).unwrap_or_else(|code| panic!("{case}: {code}"));
                assert_eq!(page_of(&memory, &scope_of(id)).hold_ms, 700, "{case}");
                assert_eq!(checks_names(&memory, id), now, "{case}");
            }
        }
    }
    assert!(
        turned.is_empty(),
        "{} of {played}:\n{}",
        turned.len(),
        turned.join("\n")
    );
}

/// "Previous State" in the defaults: a profile the page's question doesn't
/// name stays as it is.
#[test]
fn a_state_brought_back_in_the_defaults_leaves_the_profiles_alone_or_names_them() {
    let mut silent = Vec::new();
    for what in SINCE {
        let memory = with_changed(&[PROFILE]);
        undo_of(&memory, DEFAULT_PROFILE_ID, Changed::Template);
        if !change_since(&memory, PROFILE, what) || what == Since::ProfileGone {
            continue;
        }
        let kept = crate::settings::kept_workflows(&memory);
        let settings = crate::settings::load(&memory);
        let planned = PlannedChange::RestorePrevious {
            scope: Scope::Defaults,
            state: offered(&memory, &Scope::Defaults).unwrap().id,
        };
        let named = replaced_by(&settings, kept.as_ref(), &[planned], platform());
        let asked = named.layers.iter().any(|layer| layer == PROFILE)
            || named.follows.iter().any(|one| one.profile == PROFILE)
            || named.carried.iter().any(|layer| layer == PROFILE);
        let own = settings.profiles[0].own.contains(MODE);
        let (mode, checks) = (mode_in(&memory, PROFILE), checks_names(&memory, PROFILE));
        let changed = settings.profiles[0].values.workflow.clone();
        let changed = changed.filter(|workflow| !stored::lossless(workflow));
        brought_back(&memory, &Scope::Defaults).unwrap();
        let mode_stays = !own || mode_in(&memory, PROFILE) == mode;
        let workflow = workflow_in(&memory, &profile_scope());
        let workflow_stays = changed.is_none_or(|changed| same(&changed, &workflow));
        if !mode_stays || checks_names(&memory, PROFILE) != checks || !(workflow_stays || asked) {
            silent.push(format!("{what:?}"));
        }
    }
    assert!(silent.is_empty(), "{silent:?}");
}

/// "Undo" of the bar after a choice of a profile's own: with the workflow
/// the question named, else the value alone. The state offered afterwards
/// says what it brings.
#[test]
fn a_profile_s_choice_taken_back_leaves_its_workflow() {
    for mode in ["always", "never"] {
        let memory = with_profile();
        hold_ms(&memory, &profile_scope(), 700);
        let shown = mode_in(&memory, PROFILE);
        let undo = choose(&memory, PROFILE, mode);
        if replaced_something(&undo) {
            undone(&memory, PROFILE, &undo).unwrap();
        } else {
            assert!(change_since(&memory, PROFILE, Since::ChoiceReset));
        }
        assert_eq!(mode_in(&memory, PROFILE), shown, "{mode}");
        assert_eq!(page_of(&memory, &profile_scope()).hold_ms, 700, "{mode}");
        let Some(state) = offered(&memory, &profile_scope()) else {
            continue;
        };
        brought_back(&memory, &profile_scope()).unwrap();
        let (now, hold) = (
            mode_in(&memory, PROFILE),
            page_of(&memory, &profile_scope()).hold_ms,
        );
        let said = (json!(state.changes.mode), state.changes.hold_ms);
        let is = (
            json!((now != shown).then_some(now)),
            (hold != 700).then_some(hold),
        );
        assert_eq!(said, is, "{mode}");
    }
}
