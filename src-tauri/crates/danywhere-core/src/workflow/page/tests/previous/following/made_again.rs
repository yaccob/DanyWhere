//! "Redo" on the page Workflow: what takes an undo back makes the change
//! again, exactly it, and only right after its undo. Random changes, undos
//! and redos in the defaults and in a profile against a second description:
//! per layer the states one after the other, and where in them one is.

use super::sequences::Random;
use super::*;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::page::{take_back, undo_refusal};
use crate::workflow::templates::Template;

const LAYERS: [&str; 2] = [DEFAULT_PROFILE_ID, PROFILE];
const CHANGED_SINCE: &str = "changed-since";

fn scope_of(id: &str) -> Scope {
    match id {
        DEFAULT_PROFILE_ID => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

/// All the settings hold of the defaults and of every profile.
fn everything(memory: &MemoryFile) -> Value {
    let settings = crate::settings::load(memory);
    json!([settings.default_values, settings.profiles])
}

/// What layer `id` runs: its workflow, its lists and its choices.
fn layer(memory: &MemoryFile, id: &str) -> Value {
    json!(values_of(&crate::settings::load(memory), &scope_of(id)).unwrap())
}

/// What layer `id` runs, however its exits are numbered and whether its lists
/// or a drawn workflow say it, as an undo knows it (`since::holds`).
fn runs(memory: &MemoryFile, id: &str) -> Value {
    let settings = crate::settings::load(memory);
    since::noted_once_stored(json!({}), &settings, &settings, id, platform())["left"].clone()
}

/// Whether layer `id` has the defaults' workflow.
fn follows(memory: &MemoryFile, id: &str) -> bool {
    let settings = crate::settings::load(memory);
    let of = |profile: &crate::profiles::Profile| {
        profile.id == id && !profile.own.contains(crate::profiles::WORKFLOW_FIELD)
    };
    settings.profiles.iter().any(of)
}

/// The values two layers hold otherwise.
fn otherwise(a: &Value, b: &Value) -> Vec<String> {
    let fields = a.as_object().unwrap().iter();
    fields
        .filter(|(name, value)| b[name.as_str()] != **value)
        .map(|(name, _)| name.clone())
        .collect()
}

/// Takes `undo` back in layer `id`, as the window does; what takes that back.
fn taken(memory: &MemoryFile, id: &str, undo: &Value) -> Result<Option<Value>, String> {
    let mut again = None;
    crate::settings::update_made(memory, MadeBy::TakenBack, |settings| {
        again = match undo.get("op") {
            Some(_) => edit_anywhere(settings, &scope_of(id), undo)?.undo,
            None => {
                let refused = undo_refusal(settings, undo);
                let done = take_back(settings, undo, platform());
                assert_eq!(refused, done.clone().err());
                done?
            }
        };
        Ok(())
    })?;
    Ok(again)
}

/// One change of the page in layer `id`; what takes it back, `None` where it
/// changed nothing.
fn changed(memory: &MemoryFile, id: &str, random: &mut Random) -> Option<Value> {
    let scope = scope_of(id);
    let made = random.below(6);
    if made == 0 {
        let template = random.of(&Template::ALL);
        let mut undo = None;
        crate::settings::update_made(memory, MadeBy::Anew, |settings| {
            undo = Some(apply_template(settings, &scope, template, platform())?);
            Ok(())
        })
        .unwrap();
        return undo;
    }
    if made == 1 && offered(memory, &scope).is_some() {
        return brought_back(memory, &scope).ok();
    }
    let page = page_of(memory, &scope);
    let has_end =
        |exit: &EditableExit| exit.on == "press" && exit.steps[0]["do"] == json!("stop_recording");
    let end = page.exits.iter().find(|exit| has_end(exit))?.clone();
    let edit = match made {
        2 => json!({ "op": "set_hold_ms", "ms": random.of(&[400, 600, 900]) }),
        3 => renamed(end.keys.as_deref().unwrap(), random.of(&["f1", "f2", "f3"])),
        4 => json!({ "op": "remove_exit", "exit": end.id }),
        _ => {
            let steps = steps_with_key(&end.steps, random.below(2) == 0);
            json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps })
        }
    };
    let mut undo = None;
    crate::settings::update(memory, |settings| {
        undo = edit_anywhere(settings, &scope, &edit)?.undo;
        Ok(())
    })
    .ok()?;
    undo
}

/// A layer's states, oldest first, with the one it is in, and what the
/// window holds.
#[derive(Default)]
struct Steps {
    states: Vec<(Value, Value)>,
    at: usize,
    done: Vec<Value>,
    undone: Vec<Value>,
}

/// Plays `steps` steps in `layers`; how many redos went in and how many undos
/// left none.
fn play(seed: u64, steps: usize, layers: &[&'static str]) -> (usize, usize) {
    let memory = with_second_end();
    let mut random = Random(seed);
    let mut known: std::collections::BTreeMap<&str, Steps> = layers
        .iter()
        .map(|id| {
            let states = vec![(layer(&memory, id), runs(&memory, id))];
            (
                *id,
                Steps {
                    states,
                    ..Steps::default()
                },
            )
        })
        .collect();
    let (mut redone, mut without) = (0, 0);
    for step in 0..steps {
        let id = random.of(layers);
        let case = format!("seed {seed}, step {step} in {id}");
        let others: Vec<_> = layers.iter().filter(|other| **other != id).collect();
        let before: Vec<_> = others.iter().map(|other| layer(&memory, other)).collect();
        let whole = everything(&memory);
        let its = known.get_mut(id).unwrap();
        let what = random.below(5);
        if what < 2 {
            let Some(undo) = changed(&memory, id, &mut random) else {
                continue;
            };
            its.states.truncate(its.at + 1);
            its.states.push((layer(&memory, id), runs(&memory, id)));
            its.at += 1;
            its.done.push(undo);
            its.undone.clear();
        } else {
            let back = what < 4;
            let from = if back { &mut its.done } else { &mut its.undone };
            let Some(change) = from.pop() else { continue };
            match taken(&memory, id, &change) {
                Ok(again) => {
                    its.at = if back { its.at - 1 } else { its.at + 1 };
                    let now = layer(&memory, id);
                    let (was, ran) = its.states[its.at].clone();
                    if now != was {
                        // One that follows the defaults' workflow again has
                        // it as it is by now, and only what that is made of
                        // is otherwise. Beside other defaults its lists may
                        // say what was drawn before, and it does the same.
                        let runs_now = runs(&memory, id);
                        if layers.len() > 1 && runs_now == ran {
                            its.states[its.at] = (now, ran);
                        } else {
                            assert!(
                                layers.len() > 1 && follows(&memory, id),
                                "{case}, back: {back}: {:?}",
                                otherwise(&was, &now)
                            );
                            assert_eq!(
                                otherwise(&layer(&memory, DEFAULT_PROFILE_ID), &now),
                                Vec::<String>::new(),
                                "{case}"
                            );
                            its.states[its.at] = (now, runs_now);
                        }
                    }
                    redone += usize::from(!back);
                    match (again, back) {
                        (Some(again), true) => its.undone.push(again),
                        (Some(again), false) => its.done.push(again),
                        (None, _) => {
                            without += 1;
                            // The window keeps none beyond one it can't take.
                            let gone = if back { &mut its.undone } else { &mut its.done };
                            gone.clear();
                        }
                    }
                }
                // Another layer it reaches changed since.
                Err(code) => {
                    assert_eq!(code, CHANGED_SINCE, "{case}");
                    assert!(layers.len() > 1, "{case}");
                    assert!(everything(&memory) == whole, "{case}");
                    its.done.clear();
                    its.undone.clear();
                }
            }
        }
        // What another layer runs by now is where its own steps go on from,
        // as far as they still go in.
        for (other, was) in others.iter().zip(before) {
            let now = layer(&memory, other);
            if now != was {
                let its = known.get_mut(**other).unwrap();
                *its = Steps {
                    states: vec![(now, runs(&memory, other))],
                    ..Steps::default()
                };
            }
        }
    }
    (redone, without)
}

#[test]
fn a_change_undone_and_redone_leaves_everything_as_the_change_did() {
    for id in LAYERS {
        for seed in 1..=8 {
            let memory = with_second_end();
            let mut random = Random(seed * 7919);
            for _ in 0..random.below(3) {
                changed(&memory, random.of(&LAYERS), &mut random);
            }
            let Some(undo) = changed(&memory, id, &mut random) else {
                continue;
            };
            let after = everything(&memory);
            let case = format!("seed {seed} in {id}, {undo}");
            let redo = taken(&memory, id, &undo).unwrap_or_else(|code| panic!("{case}: {code}"));
            let Some(redo) = redo else { continue };
            let undone = everything(&memory);
            let again = taken(&memory, id, &redo).unwrap_or_else(|code| panic!("{case}: {code}"));
            assert!(everything(&memory) == after, "{case}, redone");
            let again = again.expect("an undo of the redo");
            taken(&memory, id, &again).unwrap_or_else(|code| panic!("{case}: {code}"));
            assert!(everything(&memory) == undone, "{case}, undone again");
        }
    }
}

#[test]
fn random_changes_undos_and_redos_in_one_layer_go_through_the_same_states() {
    for id in LAYERS {
        let (mut redone, mut without) = (0, 0);
        for seed in 1..=4 {
            let (more, none) = play(seed * 104_729, 25, &[id]);
            (redone, without) = (redone + more, without + none);
        }
        assert!(redone > 5, "{id}: only {redone} redone");
        assert!(
            without * 10 < redone,
            "{id}: {without} without, {redone} redone"
        );
    }
}

#[test]
fn random_changes_in_the_defaults_and_a_profile_never_bring_back_another_state() {
    let redone: usize = (1..=5)
        .map(|seed| play(seed * 15_485_863, 30, &LAYERS).0)
        .sum();
    assert!(redone > 5, "only {redone} redone");
}

#[test]
fn a_redo_after_another_change_is_turned_down() {
    for id in LAYERS {
        let memory = with_second_end();
        let mut undo = None;
        crate::settings::update_made(&memory, MadeBy::Anew, |settings| {
            let template = Template::SeparateKeys;
            undo = Some(apply_template(
                settings,
                &scope_of(id),
                template,
                platform(),
            )?);
            Ok(())
        })
        .unwrap();
        let redo = taken(&memory, id, &undo.unwrap()).unwrap().unwrap();
        hold_ms(&memory, &scope_of(id), 900);
        let now = everything(&memory);
        let settings = crate::settings::load(&memory);
        assert_eq!(
            undo_refusal(&settings, &redo).as_deref(),
            Some(CHANGED_SINCE),
            "{id}"
        );
        assert!(everything(&memory) == now, "{id}");
    }
}
