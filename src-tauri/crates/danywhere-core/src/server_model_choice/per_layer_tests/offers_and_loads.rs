//! What the other sequences leave out: languages that change, a server that
//! offers less for a while, a model that doesn't load, and a second server.
//! The description knows three things: a model of this computer's the person
//! chose since the last new server stays, a new server takes every layer
//! once its link opens, and neither it nor a failed load ever takes a choice
//! for this computer.

use super::*;
use crate::model_choice::{on_this_computer, stays_here};

/// The layer the model in use comes from, by the profile's own model alone.
fn layer_now(app: &FakeApp) -> String {
    layer_in_use(&app.settings()).to_string()
}

#[test]
fn a_choice_stays_whatever_the_languages_the_offer_and_a_failed_load_do() {
    let offers: [&[&str]; 4] = [&ROOM, &ROOM[..3], &ROOM[1..3], &[]];
    let layers = [DEFAULTS, WORK, HOME];
    for seed in 0..5_u64 {
        let mut state = 0x2545_F491_4F6C_DD1D ^ (seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as usize % n
        };
        let mut app = waiting();
        let mut server = 0;
        let mut theirs = std::collections::BTreeMap::<String, String>::new();
        let mut steps = Vec::new();
        for _ in 0..40 {
            let id = layers[below(3)];
            let placed = below(2) == 0;
            let model = match placed {
                true => on_this_computer(&app_id([HERE, ALSO_HERE, SERVER][below(3)])),
                false => app_id([HERE, ALSO_HERE][below(2)]),
            };
            let what = below(10);
            steps.push(format!("{what} {id} {model}"));
            match what {
                0 => {
                    let value = model.clone().into();
                    change(&app, |s| {
                        set_by_person(s, &scope(id), "selected_model", value)
                    });
                    theirs.insert(id.to_string(), model);
                }
                // From the tray: the layer in use, whichever that is.
                1 => {
                    change(&app, |s| {
                        super::super::put_in_use(s, &model, true);
                        Ok(())
                    });
                    theirs.insert(layer_now(&app), model);
                }
                2 | 3 => link_opens_with(&app, &listed(offers[below(4)])),
                4 | 5 => {
                    let one = ["de", "ja"][below(2)];
                    let spoken = serde_json::json!([one]);
                    change(&app, |s| {
                        set_by_person(s, &scope(id), "spoken_languages", spoken)
                    });
                    link_opens_with(&app, &listed(offers[below(4)]));
                }
                6 => put_in_use(&app, id),
                // Chosen, but it doesn't load; the link may open meanwhile.
                7 => {
                    let mut replaced = None;
                    change(&app, |s| {
                        replaced = Some(super::super::put_in_use(s, &model, true));
                        Ok(())
                    });
                    if below(2) == 0 {
                        link_opens(&app);
                    }
                    change(&app, |s| {
                        put_back(s, &replaced.expect("put in use"));
                        Ok(())
                    });
                    // Nothing that may go to the server comes back in its
                    // place.
                    let layer = layer_now(&app);
                    if placed && !theirs.get(&layer).is_some_and(|was| stays_here(was)) {
                        theirs.insert(layer, model);
                    }
                }
                8 => {
                    sign_in_to(&app, SERVERS[server]);
                    app = FakeApp::with(&app.settings());
                }
                _ => {
                    server = 1 - server;
                    sign_in_to(&app, SERVERS[server]);
                    theirs.retain(|_, model| stays_here(model));
                    link_opens(&app);
                    for layer in layers.iter().filter(|layer| !theirs.contains_key(**layer)) {
                        let now = model_of(&app, layer);
                        assert!(!has_files(&now), "seed {seed}, {layer}: {steps:#?}");
                    }
                }
            }
            let settings = app.settings();
            let model_in = |layer: &str| {
                let values = profiles::values_of(&settings, layer);
                values.expect("the layer").selected_model
            };
            for (layer, model) in &theirs {
                let now = model_in(layer);
                assert_eq!(&now, model, "seed {seed}, {layer}: {steps:#?}");
            }
            for layer in layers {
                assert!(!model_in(layer).is_empty(), "{layer}: {steps:#?}");
            }
        }
    }
}
