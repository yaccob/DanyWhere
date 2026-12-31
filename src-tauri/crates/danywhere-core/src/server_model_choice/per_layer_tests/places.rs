//! The place belongs to the choice (`model_choice`; the user's 680 a): what
//! is chosen for this computer never becomes the server's, whatever the
//! server offers and whatever happens to the files; only the very first sign-in
//! moves what was chosen before it.

use super::*;
use crate::model_choice::on_this_computer as here;
use crate::server_offer::{removable, Downloaded};
use crate::sharplight_server::{ServerKind, FACTORY_ADDRESS};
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
    let gone = removable(&app.settings(), &downloaded, &[], true);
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

/// 0.11.1 notes nobody's choice. Who has no server keeps every model here,
/// also once they set up a server or a key of their own; only the very first
/// sign-in moves them.
#[test]
fn an_older_store_without_a_server_is_this_computer_s_whoever_chose() {
    for due in [false, true] {
        let app = on_this_computer();
        change(&app, |s| {
            s.server_model_switch_due = due;
            Ok(())
        });
        from_before(&app);
        at_start(&app, false);
        assert_eq!(choice(&app, DEFAULTS), here(&app_id(HERE)));
        assert!(app.settings().speech_model_places_known);
        // An access key opens the link without a sign-in.
        link_opens_where(&app, true);
        assert_eq!(choice(&app, DEFAULTS), here(&app_id(HERE)));
        sign_in(&app);
        link_opens_where(&app, true);
        assert_eq!(choice(&app, DEFAULTS), app_id(SERVER));
    }
}

/// A DanyWhere server of the person's own.
const OWN_SERVER: &str = "speech.home.test:7311";

/// Settings of 0.9.7, opened by this version: no model chosen by hand since
/// and no server in use, so the switch nobody asked for is still due.
fn set_up_before_the_switch() -> FakeApp {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../danywhere-storage/settings-files/0.9.7/defaults.json"
    );
    let text = std::fs::read_to_string(file).unwrap();
    let mut stored: serde_json::Value = serde_json::from_str(&text).unwrap();
    for at in ["", "/default_values"] {
        let model = stored.pointer_mut(&format!("/settings{at}/selected_model"));
        *model.expect("the model") = app_id(HERE).into();
    }
    let file = crate::settings::testing::MemoryFile::holding(stored["settings"].clone());
    let app = FakeApp::with(&crate::settings::load(&file));
    let settings = app.settings();
    assert!(settings.server_model_switch_due && !settings.speech_model_places_known);
    assert_eq!(settings.server_kind, ServerKind::Danywhere);
    assert_eq!(crate::speech_server::server_in_use(&settings), None);
    app
}

/// The app has an access key to ask a DanyWhere server with, be one in use
/// or not (`signed_in`). Without one in use the models are this computer's,
/// also once the person sets up a server.
#[test]
fn an_older_store_without_a_server_in_use_sends_nothing_to_one_set_up_later() {
    for switched_off in ["", OWN_SERVER] {
        let app = set_up_before_the_switch();
        change(&app, |s| {
            s.server_address = switched_off.to_string();
            s.server_enabled = switched_off.is_empty();
            Ok(())
        });
        at_start(&app, true);
        change(&app, |s| {
            s.server_address = OWN_SERVER.to_string();
            s.server_enabled = true;
            Ok(())
        });
        at_start(&app, true);
        let link = FakeLink::default();
        link.connected(vec![offered(HERE, false, true)]);
        assert_eq!(
            place_of(&link, &choice(&app, DEFAULTS)),
            Some(ServerModelPlace::ChosenHere),
            "'{switched_off}'"
        );
        // Nor to a Sharplight server asked with an access key.
        change(&app, |s| {
            s.server_kind = ServerKind::Sharplight;
            s.sharplight_address = SERVERS[0].to_string();
            Ok(())
        });
        link_opens_where(&app, true);
        assert_eq!(choice(&app, DEFAULTS), here(&app_id(HERE)));
    }
}

#[test]
fn an_older_store_with_a_server_in_use_stays_on_it() {
    for (kind, address) in [
        (ServerKind::Danywhere, OWN_SERVER),
        (ServerKind::Sharplight, FACTORY_ADDRESS),
        (ServerKind::Sharplight, SERVERS[0]),
    ] {
        for due in [false, true] {
            let mut settings = on_the_server(&["de"], &app_id(BOTH));
            profiles::ensure_profiles(&mut settings);
            settings.server_kind = kind;
            settings.server_model_switch_due = due;
            match kind {
                ServerKind::Danywhere => settings.server_address = address.to_string(),
                ServerKind::Sharplight => settings.sharplight_address = address.to_string(),
            }
            let app = FakeApp::with(&settings);
            from_before(&app);
            at_start(&app, true);
            offer_known(&app);
            link_opens_where(&app, true);
            assert!(app.settings().speech_model_places_known);
            let link = FakeLink::default();
            link.connected(vec![offered(BOTH, false, true)]);
            assert_eq!(
                place_of(&link, &choice(&app, DEFAULTS)),
                Some(ServerModelPlace::Server),
                "{address}, due: {due}"
            );
        }
    }
}

/// Signed in and "Use Server" off: the app has nothing to ask with, so the
/// models are this computer's. Switched on again they stay so until the
/// person chooses the server's.
#[test]
fn an_older_store_signed_in_with_the_server_switched_off_is_this_computer_s() {
    let app = waiting();
    let switch = |on: bool| {
        change(&app, |s| {
            s.server_enabled = on;
            Ok(())
        });
    };
    switch(false);
    from_before(&app);
    at_start(&app, false);
    assert_eq!(choice(&app, DEFAULTS), here(&app_id(HERE)));
    switch(true);
    at_start(&app, true);
    link_opens_where(&app, true);
    assert_eq!(choice(&app, DEFAULTS), here(&app_id(HERE)));
    choose(&app, DEFAULTS, SERVER);
    link_opens_where(&app, true);
    assert_eq!(choice(&app, DEFAULTS), app_id(SERVER));
}

#[test]
fn an_older_store_still_waiting_leaves_what_nobody_chose_to_the_server() {
    let app = waiting();
    from_before(&app);
    at_start(&app, true);
    assert_eq!(choice(&app, DEFAULTS), app_id(HERE));
    link_opens_where(&app, true);
    assert_eq!(choice(&app, DEFAULTS), app_id(SERVER));
}

/// The settings files of 0.11.1 and 0.12.0, signed in or not: each opens,
/// every model stays, and only what no server gets today is given the place.
#[test]
fn the_files_of_earlier_versions_open_and_send_nothing_new() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../danywhere-storage/settings-files"
    );
    for version in ["0.11.0", "0.12.0"] {
        let file = format!("{folder}/{version}/settings_store.json");
        let mut text = std::fs::read_to_string(file).unwrap();
        // A model of the catalog under the id the app knows it by.
        for name in [HERE, ALSO_HERE] {
            text = text.replace(&format!("\"{name}\""), &format!("\"{}\"", app_id(name)));
        }
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        for signed_in in [false, true] {
            let file = crate::settings::testing::MemoryFile::holding(stored["settings"].clone());
            let mut settings = crate::settings::load(&file);
            assert!(!settings.profiles.is_empty(), "{version}: not the file");
            settings.server_kind = crate::sharplight_server::ServerKind::Sharplight;
            settings.server_enabled = true;
            settings.speech_model_places_known = false;
            let models = |settings: &AppSettings| -> Vec<String> {
                let layers = Layer::all(settings).into_iter();
                layers.map(|layer| layer.model).collect()
            };
            let before = models(&settings);
            assert!(before.iter().any(|model| here(model) != *model));
            if signed_in {
                let address = settings.sharplight_address.clone();
                signed_in_before(&mut settings, &address, &before);
            }
            places_from_before(&mut settings, signed_in, &|_| true);
            let after = models(&settings);
            let expected: Vec<String> = match signed_in {
                // It may dictate there today, so its offer tells.
                true => before.clone(),
                false => before.iter().map(|model| here(model)).collect(),
            };
            assert_eq!(after, expected, "{version}, signed in: {signed_in}");
            assert_eq!(settings.speech_model_places_known, !signed_in);
            let nobody = |_: &str| false;
            places_by_offer(&mut settings, &nobody, &|_| true);
            let own: Vec<String> = before.iter().map(|model| here(model)).collect();
            assert_eq!(models(&settings), own, "{version}: nothing is offered");
        }
    }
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

/// The place alone says whose choice it is, also where no note does.
#[test]
fn a_choice_for_this_computer_without_a_note_is_left_alone_too() {
    let app = waiting();
    choose_here(&app, WORK, BOTH);
    choose_here(&app, HOME, HERE);
    change(&app, |s| {
        s.speech_models_chosen_by_person.clear();
        Ok(())
    });
    link_opens_where(&app, true);
    assert_eq!(choice(&app, WORK), here(&app_id(BOTH)));
    assert_eq!(choice(&app, HOME), here(&app_id(HERE)));
    assert_eq!(choice(&app, DEFAULTS), app_id(SERVER));
    assert!(
        !app.settings().server_model_switch_due,
        "every layer is done"
    );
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

/// A choice in the sequences: the model and whether it is for here.
type Choice = (&'static str, bool);

/// The rule in its own words: the choice of each layer, and which of them
/// a sign-in made due.
struct Said {
    /// The server signed in to last.
    server: Option<usize>,
    /// The server the settings name.
    at: usize,
    layers: Vec<(String, Choice, bool)>,
}

impl Said {
    /// The very first sign-in takes every place; any to another server than
    /// the last one makes the layers without a place due.
    fn signs_in(&mut self, server: usize) {
        self.at = server;
        let before = self.server.replace(server);
        if before == Some(server) {
            return;
        }
        for (_, choice, due) in &mut self.layers {
            choice.1 &= before.is_some();
            *due = !choice.1;
        }
    }

    /// Whether a link can open: not before a sign-in, nor between the offer,
    /// which only shows to a person signed out, and the next one.
    fn may_open(&self) -> bool {
        self.server.is_some_and(|server| server != NO_SERVER)
    }

    fn link_opens(&mut self) {
        for (_, choice, due) in &mut self.layers {
            if std::mem::take(due) && ![SERVER, ALSO_SERVER].contains(&choice.0) {
                *choice = (SERVER, false);
            }
        }
    }
}

#[test]
fn whatever_happens_only_the_very_first_sign_in_takes_a_place() {
    for seed in 0..8_u64 {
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
            server: None,
            at: 0,
            layers: [DEFAULTS, WORK, HOME]
                .map(|id| (id.to_string(), (HERE, true), false))
                .into(),
        };
        let mut steps = Vec::new();
        for step in 0..30 {
            let layer = below(said.layers.len());
            let id = said.layers[layer].0.clone();
            let what = below(13);
            steps.push(format!("{what} {id}"));
            match what {
                0 => {
                    let server = below(2);
                    steps.push(format!("  to {server}"));
                    sign_in_at(&app, server);
                    said.signs_in(server);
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
                5 | 6 if said.may_open() => {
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
                // The server offers nothing for a while: nothing moves.
                9 if said.may_open() => link_opens_with(&app, &listed(&[])),
                // Chosen for this computer in the layer in use, but it
                // doesn't load: only what ran here alone before comes back.
                10 => {
                    let model = [HERE, ALSO_HERE, SERVER][below(3)];
                    let in_use = layer_in_use(&app.settings()).to_string();
                    steps.push(format!("  fails in {in_use}: {model}"));
                    let mut replaced = None;
                    change(&app, |s| {
                        let choice = here(&app_id(model));
                        replaced = Some(super::super::put_in_use(s, &choice, true));
                        Ok(())
                    });
                    change(&app, |s| {
                        put_back(s, &replaced.expect("put in use"));
                        Ok(())
                    });
                    let mut layers = said.layers.iter_mut();
                    let layer = layers.find(|(id, ..)| *id == in_use).expect("in use");
                    if !layer.1 .1 {
                        *layer = (in_use, (model, true), false);
                    }
                }
                // Every setting reset; the sign-in stays, and the person
                // sets up their two profiles once more.
                11 if below(3) == 0 => {
                    let backup = crate::settings::reset::testing::MemoryBackup::default();
                    let kept = said.server.is_some();
                    crate::settings::reset::reset_all(&*app.settings_file(), &backup, 1, &|_| kept)
                        .expect("reset");
                    change(&app, |s| {
                        s.spoken_languages = languages(&["de"]);
                        for (id, name) in [(WORK, "Work"), (HOME, "Home")] {
                            let profile = profiles::profile_for_test(s, id, name, |_| {});
                            s.profiles.push(profile);
                        }
                        Ok(())
                    });
                    // Its server is the one signed in to, whatever the
                    // offer asked for.
                    said.server = said.server.map(|_| said.at);
                    said.layers = [DEFAULTS, WORK, HOME]
                        .map(|id| (id.to_string(), (ALSO_HERE, true), false))
                        .into();
                    for id in [DEFAULTS, WORK, HOME] {
                        choose_here(&app, id, ALSO_HERE);
                    }
                }
                // The offer to dictate on the server is shown: the next
                // sign-in moves what has no place, to the same server too.
                12 if below(3) == 0 => {
                    change(&app, |s| {
                        crate::server_offer::seen(s);
                        Ok(())
                    });
                    if said.server.is_some() {
                        said.server = Some(NO_SERVER);
                    }
                }
                _ => continue,
            }
            let settings = app.settings();
            for (id, (model, for_here), _) in &said.layers {
                let expected = match for_here {
                    true => here(&app_id(model)),
                    false => app_id(model),
                };
                let values = profiles::values_of(&settings, id).expect("the layer");
                assert_eq!(
                    values.selected_model, expected,
                    "seed {seed}, {id}: {steps:#?}"
                );
            }
        }
    }
}

/// No server of [`SERVERS`].
const NO_SERVER: usize = 9;

/// Signs in to the server the settings then name.
fn sign_in_at(app: &FakeApp, server: usize) {
    change(app, |s| {
        s.sharplight_address = SERVERS[server].to_string();
        Ok(())
    });
    sign_in_to(app, SERVERS[server]);
}

fn import_at(app: &FakeApp, yaml: &str, now: i64) -> String {
    let shown = preview(yaml, &app.settings()).expect("a preview");
    let (keep, consent) = (KeyConflictChoice::Keep, &shown.needs_consent);
    let now = 1_795_300_001_000 + now;
    import_beside(app, yaml, None, keep, consent, now, &has_files)
        .expect("imported")
        .profile
        .expect("a profile")
        .id
}
