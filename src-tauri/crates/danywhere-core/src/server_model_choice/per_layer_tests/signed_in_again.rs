//! What the person chose since the first sign-in to a server stays on this
//! computer whatever happens to the sign-in and the link after it, and where
//! nobody has signed in, only what is in use follows a server.

use super::*;

/// The app's start with a sign-in kept: the settings as `stored`.
fn started(stored: serde_json::Value) -> FakeApp {
    let app = FakeApp::with(&serde_json::from_value(stored).unwrap());
    change(&app, |s| {
        signed_in_before(s, SERVERS[0], &[app_id(HERE), app_id(ALSO_HERE)]);
        Ok(())
    });
    app
}

/// The settings as a version without the notes `gone` wrote them.
fn written_without(app: &FakeApp, gone: &[&str]) -> serde_json::Value {
    let mut stored = serde_json::to_value(app.settings()).unwrap();
    let fields = stored.as_object_mut().unwrap();
    for field in gone {
        fields.remove(*field);
    }
    stored
}

const NOTES: [&str; 2] = ["speech_models_chosen_by_person", "signed_in_server"];

#[test]
fn a_choice_stays_when_the_person_signs_in_to_the_server_again() {
    for let_in_between in [false, true] {
        let app = on_this_computer();
        sign_in(&app);
        choose(&app, WORK, ALSO_HERE);
        choose(&app, DEFAULTS, HERE);
        if let_in_between {
            link_opens(&app);
        }
        sign_in(&app);
        link_opens(&app);
        use_each(&app);
        dictates_with(&app, WORK, ALSO_HERE);
        dictates_with(&app, DEFAULTS, HERE);
    }
}

#[test]
fn a_model_nobody_chose_still_waits_for_the_server_after_a_second_sign_in() {
    let app = on_this_computer();
    sign_in(&app);
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    link_opens(&app);
    dictates_with(&app, WORK, ALSO_HERE);
    dictates_with(&app, DEFAULTS, SERVER);
}

#[test]
fn a_first_sign_in_to_another_server_and_one_from_the_offer_move_every_layer() {
    for from_offer in [false, true] {
        let app = on_this_computer();
        sign_in(&app);
        choose(&app, WORK, ALSO_HERE);
        choose(&app, DEFAULTS, HERE);
        if from_offer {
            change(&app, |s| {
                crate::server_offer::seen(s);
                Ok(())
            });
        }
        sign_in_to(&app, SERVERS[usize::from(!from_offer)]);
        link_opens(&app);
        dictates_with(&app, WORK, SERVER);
        dictates_with(&app, DEFAULTS, SERVER);
    }
}

/// 0.11.1 notes no choice at all, 0.12.0 not the server signed in to.
#[test]
fn an_update_while_signed_in_moves_no_model_a_profile_has_of_its_own() {
    for gone in [&NOTES[..], &NOTES[1..]] {
        for due in [false, true] {
            let old = on_this_computer();
            choose(&old, WORK, ALSO_HERE);
            change(&old, |s| {
                s.server_model_switch_due = due;
                s.speech_models_chosen_by_person.clear();
                Ok(())
            });
            let app = started(written_without(&old, gone));
            link_opens(&app);
            use_each(&app);
            dictates_with(&app, WORK, ALSO_HERE);
            // The defaults move where that version was about to move them.
            dictates_with(&app, DEFAULTS, if due { SERVER } else { HERE });
            sign_in(&app);
            link_opens(&app);
            use_each(&app);
            dictates_with(&app, WORK, ALSO_HERE);
        }
    }
}

/// An access key opens the link without a sign-in.
#[test]
fn where_nobody_signed_in_a_profile_not_in_use_stays() {
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    change(&app, |s| {
        s.server_model_switch_due = true;
        s.speech_models_chosen_by_person.clear();
        Ok(())
    });
    link_opens(&app);
    dictates_with(&app, DEFAULTS, SERVER);
    dictates_with(&app, WORK, ALSO_HERE);
    assert!(!app.settings().server_model_switch_due);
    use_each(&app);
    dictates_with(&app, WORK, ALSO_HERE);
}

/// What the person set by hand in each layer since the first sign-in is all
/// this description knows: such a layer holds that model until the person
/// changes it, whatever the server, the sign-in and the app's starts do.
#[test]
fn no_sequence_moves_what_the_person_chose_since_the_first_sign_in() {
    for seed in 0..12_u64 {
        let mut state = 0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0x5851_F42D_4C95);
        let mut below = |n: usize| {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
        };
        let mut app = on_this_computer();
        sign_in(&app);
        let mut layers = vec![DEFAULTS.to_string(), WORK.to_string(), HOME.to_string()];
        let mut theirs = std::collections::BTreeMap::<String, &str>::new();
        let mut steps = Vec::new();
        for step in 0..40 {
            let id = layers[below(layers.len())].clone();
            let what = below(12);
            steps.push(format!("{what} {id}"));
            match what {
                0..=2 => {
                    let model = [HERE, ALSO_HERE][below(2)];
                    choose(&app, &id, model);
                    theirs.insert(id, model);
                }
                3 | 4 => link_opens(&app),
                // The server is away: the link has no map.
                5 => assert!(change_nothing_without_a_link(&app)),
                6 => sign_in(&app),
                7 => put_in_use(&app, &id),
                8 => app = started(serde_json::to_value(app.settings()).unwrap()),
                9 => app = started(written_without(&app, &NOTES[1..])),
                10 if id != DEFAULTS && layers.len() < 7 => {
                    let file = export(&app, &id);
                    let come = import(&app, &file);
                    if let Some(model) = theirs.get(&id).copied() {
                        theirs.insert(come.clone(), model);
                    }
                    layers.push(come);
                }
                11 if id != DEFAULTS => {
                    let taken = reset(&app, &id);
                    if below(2) == 0 {
                        link_opens(&app);
                        undo(&app, &taken);
                        link_opens(&app);
                    } else {
                        theirs.remove(&id);
                    }
                }
                _ => {
                    let copy = duplicate(&app, &id, 100 + step);
                    // A copy of the defaults follows them.
                    if let Some(model) = theirs.get(&id).copied().filter(|_| id != DEFAULTS) {
                        theirs.insert(copy.clone(), model);
                    }
                    layers.push(copy);
                }
            }
            let settings = app.settings();
            for (layer, model) in &theirs {
                let values = profiles::values_of(&settings, layer).expect("the layer");
                assert_eq!(
                    values.selected_model,
                    app_id(model),
                    "seed {seed}, layer {layer}: {steps:#?}"
                );
            }
        }
    }
}

/// Whether the app leaves everything as it is while no link is open.
fn change_nothing_without_a_link(app: &FakeApp) -> bool {
    let mut settings = app.settings();
    let files = has_files(&settings.selected_model);
    switch_others(&mut settings, None).is_empty()
        && model_to_choose(&settings, None, files).is_none()
        && !switch_settled(&settings, None)
}
