//! Whose a workflow is, built by a person or chosen
//! ([`crate::workflow::stored::whose`]), beside its completing: a built one
//! of an older file stays one press of "Previous State" away, and completing
//! makes no built one a chosen one, nor the other way round.

use super::super::own_keys::{end, Rig, WORK};
use super::*;
use crate::profile_layers::set_default_values;
use crate::workflow::complete::{complete, is_marked};
use crate::workflow::stored::whose::{fill_in, of_now, Templates};

fn stored_of(rig: &Rig, id: &str) -> Value {
    of_layer(&rig.settings, id).unwrap().clone()
}

fn bare_of(stored: &Value) -> Workflow {
    bare(&Workflow::from_json(stored).unwrap())
}

fn apply(rig: &mut Rig, id: &str, template: Template) {
    let platform = rig.platform;
    rig.store_made(MadeBy::Anew, |settings| {
        let undo = apply_template(settings, id, template, platform);
        undo.map(drop).map_err(|refused| refused.code)
    })
    .unwrap();
}

/// One press of "Previous State" in layer `id`.
fn one_press(rig: &mut Rig, id: &str) {
    let (kept, platform) = (rig.kept.clone(), rig.platform);
    let state = previous(&rig.settings, Some(&kept), id, platform).unwrap();
    rig.store_made(MadeBy::Restored, |settings| {
        let undo = restore(settings, Some(&kept), id, &state.id, platform);
        undo.map(drop).map_err(|refused| refused.code)
    })
    .unwrap();
}

/// `kept` as 0.12.0 wrote it, which says of no workflow whose it is.
fn without_whose(kept: &mut Kept) {
    for layer in kept.layers.values_mut() {
        layer.whose_now = None;
        for state in &mut layer.before {
            state.whose = None;
            state.made_anew = false;
            state.after_a_gap = false;
        }
    }
}

/// Whose the workflow of layer `id` is where nothing is noted.
fn told(rig: &Rig, id: &str) -> (Whose, bool) {
    let mut kept = rig.kept.clone();
    without_whose(&mut kept);
    let templates = Templates::of(&rig.settings, rig.platform);
    let mut layer = kept.layers.remove(id);
    if let Some(layer) = &mut layer {
        fill_in(layer, &templates);
    }
    of_now(&rig.settings, layer.as_ref(), id, &templates)
}

#[test]
fn an_older_built_workflow_comes_back_as_it_was_by_one_press_after_a_template() {
    for platform in systems_changed_here() {
        for template in Template::ALL {
            for (noted, made_anew) in [(true, false), (true, true), (false, false), (false, true)] {
                let name = format!("{template:?} on {platform:?}, {noted}, {made_anew}");
                // Built with the switch off, as in the builds before.
                let mut rig = Rig::on(platform);
                let more = one_more_end(&rig.settings);
                rig.edit(WORK, &more).unwrap();
                let built = stored_of(&rig, WORK);
                if !noted {
                    without_whose(&mut rig.kept);
                }
                switched_on(|| {
                    rig.restart();
                    assert_eq!(stored_of(&rig, WORK), built, "{name}: read");
                    let runs_complete = is_marked(&rig.runs(WORK).workflow);
                    assert!(runs_complete, "{name}: read");
                    apply(&mut rig, WORK, template);
                    if made_anew {
                        let ends = json!([
                            end("e", "ctrl+space"),
                            end("e1", "ctrl+f1"),
                            end("e2", "ctrl+f6"),
                        ]);
                        let before = stored_of(&rig, WORK);
                        rig.store(|settings| set_default_values(settings, &[("end_keys", ends)]))
                            .unwrap();
                        assert!(!same_workflow(&stored_of(&rig, WORK), &before), "{name}");
                    }
                    let replaced = stored_of(&rig, WORK);
                    assert!(replaced.get(COMPLETE).is_some(), "{name}");

                    one_press(&mut rig, WORK);
                    let back = stored_of(&rig, WORK);
                    assert_eq!(bare_of(&back), bare_of(&built), "{name}: brought back");
                    let (values, settings) = (rig.values(WORK), &rig.settings);
                    let hold_ms = settings.hold_threshold_ms;
                    let library = settings.keyboard_implementation;
                    let refused = why_not(&values, hold_ms, platform, library);
                    assert_eq!(refused, None, "{name}");
                    let (made, source) = runs(&values, hold_ms, platform, library);
                    assert_eq!(source, Source::Stored, "{name}");
                    assert!(is_marked(&made.workflow), "{name}");
                    assert!(make(&values, hold_ms, platform, library).runs, "{name}");

                    one_press(&mut rig, WORK);
                    let again = stored_of(&rig, WORK);
                    assert!(same_workflow(&again, &replaced), "{name}: and forth");
                });
            }
        }
    }
}

#[test]
fn completing_makes_no_chosen_workflow_a_built_one_nor_the_other_way_round() {
    for platform in systems_changed_here() {
        for template in Template::ALL {
            for (id, completed) in [
                (DEFAULT_PROFILE_ID, false),
                (DEFAULT_PROFILE_ID, true),
                (WORK, false),
                (WORK, true),
            ] {
                let name = format!("{template:?} on {platform:?} in {id}, {completed}");
                let mut rig = Rig::on(platform);
                if !completed {
                    switched_off(|| apply(&mut rig, id, template));
                }
                switched_on(|| {
                    rig.restart();
                    if completed {
                        apply(&mut rig, id, template);
                    }
                    let stored = stored_of(&rig, id);
                    assert_eq!(stored.get(COMPLETE).is_some(), completed, "{name}");
                    assert_eq!(told(&rig, id), (Whose::Chosen, false), "{name}");
                    if !completed {
                        // The circles completing makes, drawn by a person.
                        let mut drawn = complete(&bare_of(&stored));
                        drawn.extra.remove(COMPLETE);
                        let drawn = changed_form(&drawn, "", &rig.values(id));
                        let mut by_hand = Rig {
                            settings: rig.settings.clone(),
                            kept: rig.kept.clone(),
                            platform,
                        };
                        put_layer(&mut by_hand.settings, id, drawn, id == WORK);
                        assert_eq!(told(&by_hand, id), (Whose::Built, false), "{name}, drawn");
                    }
                    let named = Edit::SetCircleName {
                        circle: Target::Circle(1),
                        name: Some("Runs on".to_string()),
                    };
                    rig.edit(id, &named).unwrap();
                    let stored = stored_of(&rig, id);
                    assert!(stored.get(COMPLETE).is_some(), "{name}, named");
                    assert_eq!(told(&rig, id), (Whose::Built, false), "{name}, named");
                });
            }
        }
    }
}

#[test]
fn the_starting_picture_is_chosen_whether_completed_or_not() {
    for platform in SYSTEMS {
        let of_a_new_installation = || {
            let factory = crate::settings::get_default_settings_for(&facts(platform));
            let factory = serde_json::to_value(factory).unwrap();
            let mut settings = crate::settings::loaded_for(&facts(platform), factory);
            settle(&mut settings, platform, None);
            let templates = Templates::of(&settings, platform);
            of_now(&settings, None, DEFAULT_PROFILE_ID, &templates)
        };
        let chosen = (Whose::Chosen, false);
        assert_eq!(of_a_new_installation(), chosen, "{platform:?}, as it is");
        switched_on(|| assert_eq!(of_a_new_installation(), chosen, "{platform:?}, completed"));
    }
}
