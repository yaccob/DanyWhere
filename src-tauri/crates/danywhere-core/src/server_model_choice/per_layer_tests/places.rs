//! The place belongs to the choice (`model_choice`; the user's 680 a): what
//! is chosen for this computer never becomes the server's, whatever the
//! server offers and whatever happens to the files; only the first sign-in
//! moves what was chosen before it.

use super::*;
use crate::model_choice::{on_this_computer as here, stays_here};
use crate::server_offer::{removable, Downloaded};
use crate::speech_server::testing::{offered, FakeLink};
use crate::speech_server::{place_of, ServerModelPlace};

/// The model that lies here and that the server offers too.
const BOTH: &str = SERVER;

fn choose_here(app: &FakeApp, id: &str, model: &str) {
    let value = serde_json::Value::String(here(&app_id(model)));
    change(app, |s| {
        set_by_person(s, &scope(id), "selected_model", value)
    });
}

/// The app's rules at an open link, where the model's files are here or not.
fn link_opens_where(app: &FakeApp, files: bool) {
    let map = listed(&ROOM);
    change(app, |s| {
        switch_others(s, Some(&map));
        if let Some(model) = model_to_choose(s, Some(&map), files) {
            super::super::put_in_use(s, &model, false);
        }
        if switch_settled(s, Some(&map)) {
            s.server_model_switch_due = false;
        }
        Ok(())
    });
}

fn choice(app: &FakeApp, id: &str) -> String {
    model_of(app, id)
}

#[test]
fn chosen_here_while_waiting_stays_here_once_the_server_lets_the_person_in() {
    for id in [DEFAULTS, WORK] {
        let app = waiting();
        choose_here(&app, id, BOTH);
        put_in_use(&app, id);
        link_opens_where(&app, true);
        assert_eq!(choice(&app, id), here(&app_id(BOTH)), "{id}");
        assert!(!app.settings().server_model_switch_due);
        // And at every later link, signed in again too.
        sign_in(&app);
        link_opens_where(&app, true);
        assert_eq!(choice(&app, id), here(&app_id(BOTH)), "{id}");
    }
}

#[test]
fn chosen_here_before_the_first_sign_in_moves_with_it() {
    let app = on_this_computer();
    choose_here(&app, DEFAULTS, BOTH);
    choose_here(&app, WORK, HERE);
    sign_in(&app);
    link_opens_where(&app, true);
    for id in [DEFAULTS, WORK, HOME] {
        assert_eq!(choice(&app, id), app_id(SERVER), "{id}");
    }
}

#[test]
fn a_link_that_opens_without_a_sign_in_moves_nothing_chosen_here() {
    let app = on_this_computer();
    choose_here(&app, DEFAULTS, BOTH);
    link_opens_where(&app, true);
    assert_eq!(choice(&app, DEFAULTS), here(&app_id(BOTH)));
}

#[test]
fn a_model_chosen_here_whose_files_are_gone_is_not_replaced_by_the_servers() {
    for due in [false, true] {
        let app = waiting();
        link_opens_where(&app, true);
        choose_here(&app, DEFAULTS, BOTH);
        change(&app, |s| {
            s.server_model_switch_due = due;
            Ok(())
        });
        link_opens_where(&app, false);
        assert_eq!(choice(&app, DEFAULTS), here(&app_id(BOTH)), "due: {due}");
    }
}

#[test]
fn a_file_of_the_persons_own_that_is_gone_is_not_replaced_by_the_servers() {
    let app = waiting();
    link_opens_where(&app, true);
    change(&app, |s| {
        set_by_person(s, &Scope::Defaults, "selected_model", "my-canary".into())
    });
    link_opens_where(&app, false);
    assert_eq!(choice(&app, DEFAULTS), "my-canary");
}

#[test]
fn the_same_model_in_two_places_is_two_choices() {
    let app = waiting();
    link_opens_where(&app, true);
    choose_here(&app, WORK, BOTH);
    choose(&app, HOME, BOTH);
    let link = FakeLink::default();
    link.connected(vec![offered(BOTH, false, true)]);
    for (id, place) in [
        (WORK, ServerModelPlace::ChosenHere),
        (HOME, ServerModelPlace::Server),
        (DEFAULTS, ServerModelPlace::Server),
    ] {
        assert_eq!(place_of(&link, &choice(&app, id)), Some(place), "{id}");
    }
    // The place goes along: a copy, a file, the defaults, and "Undo".
    let copy = duplicate(&app, WORK, 7);
    let brought = import(&app, &export(&app, WORK));
    for id in [copy, brought] {
        assert_eq!(choice(&app, &id), here(&app_id(BOTH)), "{id}");
    }
    let taken = adopt(&app, WORK);
    assert_eq!(choice(&app, DEFAULTS), here(&app_id(BOTH)));
    undo(&app, &taken);
    assert_eq!(choice(&app, DEFAULTS), app_id(BOTH));
    assert_eq!(choice(&app, WORK), here(&app_id(BOTH)));
}

#[test]
fn the_offers_box_deletes_no_model_some_layer_chose_for_this_computer() {
    let app = waiting();
    link_opens_where(&app, true);
    choose_here(&app, WORK, BOTH);
    choose_here(&app, DEFAULTS, ALSO_HERE);
    let downloaded: Vec<Downloaded> = [BOTH, ALSO_HERE, HERE]
        .map(|model| Downloaded {
            id: app_id(model),
            custom: false,
        })
        .into();
    let gone = removable(&app.settings(), &downloaded, true);
    assert_eq!(gone, [app_id(HERE)]);
}

/// A store from before a choice named its place.
fn from_before(app: &FakeApp) {
    change(app, |s| {
        s.speech_model_places_known = false;
        Ok(())
    });
}

fn at_start(app: &FakeApp, signed_in: bool) {
    change(app, |s| {
        places_from_before(s, signed_in, &|_| true);
        Ok(())
    });
}

fn offer_known(app: &FakeApp) {
    change(app, |s| {
        places_by_offer(s, &|model| model == app_id(BOTH), &|_| true);
        Ok(())
    });
}

#[test]
fn an_older_store_that_never_signed_in_keeps_the_persons_choice_here() {
    let app = on_this_computer();
    choose(&app, DEFAULTS, BOTH);
    choose(&app, WORK, ALSO_HERE);
    from_before(&app);
    at_start(&app, false);
    assert_eq!(choice(&app, DEFAULTS), here(&app_id(BOTH)));
    assert_eq!(choice(&app, WORK), here(&app_id(ALSO_HERE)));
    assert_eq!(choice(&app, HOME), here(&app_id(BOTH)), "it follows");
    // Once: a server's line taken later stays the server's.
    choose(&app, HOME, BOTH);
    at_start(&app, false);
    assert_eq!(choice(&app, HOME), app_id(BOTH));
}

#[test]
fn an_older_store_keeps_a_model_nobody_is_known_to_have_chosen_without_a_place() {
    let app = on_this_computer();
    from_before(&app);
    at_start(&app, false);
    assert_eq!(choice(&app, DEFAULTS), app_id(HERE));
    assert!(app.settings().speech_model_places_known);
}

#[test]
fn an_older_store_still_waiting_keeps_what_was_chosen_since_the_sign_in() {
    let app = waiting();
    choose(&app, WORK, BOTH);
    from_before(&app);
    at_start(&app, true);
    link_opens_where(&app, true);
    assert_eq!(choice(&app, WORK), here(&app_id(BOTH)));
    assert_eq!(choice(&app, DEFAULTS), app_id(SERVER));
}

#[test]
fn an_older_store_that_dictates_through_the_server_goes_on_there() {
    let app = waiting();
    link_opens_where(&app, true);
    choose(&app, WORK, BOTH);
    choose(&app, HOME, ALSO_HERE);
    from_before(&app);
    at_start(&app, true);
    assert_eq!(choice(&app, WORK), app_id(BOTH));
    assert!(!app.settings().speech_model_places_known, "the offer tells");
    offer_known(&app);
    assert_eq!(choice(&app, DEFAULTS), app_id(SERVER));
    assert_eq!(choice(&app, WORK), app_id(BOTH));
    // This computer writes with it today, and goes on should the server
    // offer it.
    assert_eq!(choice(&app, HOME), here(&app_id(ALSO_HERE)));
    // Nothing more moves by itself.
    choose(&app, HOME, BOTH);
    offer_known(&app);
    assert_eq!(choice(&app, HOME), app_id(BOTH));
}

#[test]
fn a_new_installation_has_nothing_to_find_out() {
    let settings = crate::settings::get_default_settings();
    assert!(settings.speech_model_places_known);
}

#[test]
fn a_list_hands_a_bare_id_for_the_server_only_where_it_offers_the_model() {
    for (offers, stored) in [(true, app_id(BOTH)), (false, here(&app_id(BOTH)))] {
        let app = waiting();
        change(&app, |s| {
            let value = app_id(BOTH).into();
            let scope = scope(WORK);
            taken_by_person(s, &scope, "selected_model", value, &|_| offers, &|_| true)
        });
        assert_eq!(choice(&app, WORK), stored);
    }
}

#[test]
fn an_older_profile_file_in_doubt_is_for_this_computer() {
    let app = waiting();
    choose(&app, WORK, BOTH);
    let older: String = export(&app, WORK)
        .lines()
        .filter(|line| !line.contains("speech_model_chosen"))
        .map(|line| format!("{line}\n"))
        .collect();
    let id = import(&app, &older);
    assert!(stays_here(&choice(&app, &id)));
}

/// A choice in the sequences: the model and whether it is for here.
type Choice = (&'static str, bool);

/// The rule in its own words: the choice of each layer, and which of them
/// a sign-in made due.
struct Said {
    signed_in: bool,
    layers: Vec<(String, Choice, bool)>,
}

impl Said {
    fn link_opens(&mut self) {
        for (_, choice, due) in &mut self.layers {
            if std::mem::take(due) && ![SERVER, ALSO_SERVER].contains(&choice.0) {
                *choice = (SERVER, false);
            }
        }
    }
}

#[test]
fn whatever_happens_only_the_first_sign_in_takes_a_place() {
    for seed in 0..60_u64 {
        let mut at = 0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0x0123_4567_89AB);
        let mut below = |n: usize| {
            at ^= at >> 12;
            at ^= at << 25;
            at ^= at >> 27;
            (at.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
        };
        let mut app = on_this_computer();
        for id in [WORK, HOME] {
            choose_here(&app, id, HERE);
        }
        choose_here(&app, DEFAULTS, HERE);
        let mut said = Said {
            signed_in: false,
            layers: [DEFAULTS, WORK, HOME]
                .map(|id| (id.to_string(), (HERE, true), false))
                .into(),
        };
        let mut steps = Vec::new();
        for step in 0..30 {
            let layer = below(said.layers.len());
            let id = said.layers[layer].0.clone();
            let what = below(9);
            steps.push(format!("{what} {id}"));
            match what {
                0 => {
                    sign_in(&app);
                    if !std::mem::replace(&mut said.signed_in, true) {
                        for (_, choice, due) in &mut said.layers {
                            (choice.1, *due) = (false, true);
                        }
                    }
                }
                1 | 2 => {
                    let model = [HERE, ALSO_HERE, SERVER][below(3)];
                    steps.push(format!("  here: {model}"));
                    choose_here(&app, &id, model);
                    said.layers[layer] = (id, (model, true), false);
                }
                3 => {
                    let model = [SERVER, ALSO_SERVER][below(2)];
                    choose(&app, &id, model);
                    said.layers[layer] = (id, (model, false), false);
                }
                4 => put_in_use(&app, &id),
                // The link opens; files of the model in use here or gone.
                5 | 6 if said.signed_in => {
                    link_opens_where(&app, what == 5);
                    said.link_opens();
                }
                7 if id != DEFAULTS && said.layers.len() < 6 => {
                    let copy = match step % 2 {
                        0 => duplicate(&app, &id, step),
                        _ => {
                            let file = export(&app, &id);
                            import_at(&app, &file, step)
                        }
                    };
                    let (_, choice, due) = said.layers[layer].clone();
                    said.layers.push((copy, choice, due));
                }
                8 => app = FakeApp::with(&app.settings()),
                _ => continue,
            }
            for (id, (model, for_here), _) in &said.layers {
                let expected = match for_here {
                    true => here(&app_id(model)),
                    false => app_id(model),
                };
                assert_eq!(choice(&app, id), expected, "seed {seed}, {id}: {steps:#?}");
            }
        }
    }
}

fn import_at(app: &FakeApp, yaml: &str, now: i64) -> String {
    let shown = preview(yaml, &app.settings()).expect("a preview");
    let (keep, consent) = (KeyConflictChoice::Keep, &shown.needs_consent);
    let now = 1_795_300_001_000 + now;
    import_stored(app, yaml, None, keep, consent, now)
        .expect("imported")
        .profile
        .expect("a profile")
        .id
}
