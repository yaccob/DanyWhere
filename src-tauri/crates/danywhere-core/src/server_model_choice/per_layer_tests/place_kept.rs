//! What is chosen for this computer stays so, on every way a choice goes and
//! through what happens after the very first sign-in: a second server, the
//! offer, a load that fails, a reset, and a profile's file from before a
//! choice named its place. In the setting and in its note stands the same
//! choice, with its place.

use super::*;
use crate::model_choice::{on_this_computer as here, stays_here};
use crate::settings::reset::{reset_all, restore, testing::MemoryBackup};

/// The model that lies here and that the server offers too.
const BOTH: &str = SERVER;

fn chosen(model: &str) -> String {
    here(&app_id(model))
}

fn choose_here(app: &FakeApp, id: &str, model: &str) {
    let value = chosen(model).into();
    change(app, |s| {
        set_by_person(s, &scope(id), "selected_model", value)
    });
}

/// Layer `id` holds `model` for this computer, and its note says the same.
fn is_here(app: &FakeApp, id: &str, model: &str, way: &str) {
    assert_eq!(model_of(app, id), chosen(model), "{way}: the setting");
    let settings = app.settings();
    let note = settings.speech_models_chosen_by_person.get(id);
    assert_eq!(note, Some(&chosen(model)), "{way}: the note");
}

/// The sign-in is let in and the link opens in every layer.
fn let_in(app: &FakeApp) {
    link_opens(app);
    use_each(app);
}

#[test]
fn every_way_a_choice_goes_takes_its_place_and_its_note_along() {
    let app = waiting();
    let_in(&app);
    choose_here(&app, WORK, BOTH);
    is_here(&app, WORK, BOTH, "the page");

    // The tray, the footer: whatever is in use.
    put_in_use(&app, HOME);
    change(&app, |s| {
        super::super::put_in_use(s, &chosen(ALSO_HERE), true);
        Ok(())
    });
    is_here(&app, layer_in_use(&app.settings()), ALSO_HERE, "the tray");

    let copy = duplicate(&app, WORK, 7);
    is_here(&app, &copy, BOTH, "a copy");
    let brought = import(&app, &export(&app, WORK));
    is_here(&app, &brought, BOTH, "a file");

    choose_here(&app, DEFAULTS, HERE);
    let _ = reset(&app, WORK);
    assert_eq!(
        model_of(&app, WORK),
        chosen(HERE),
        "it follows the defaults"
    );
    hold(&app, WORK);
    is_here(&app, WORK, HERE, "held as its own");
    choose_here(&app, WORK, BOTH);
    let taken = adopt(&app, WORK);
    is_here(&app, DEFAULTS, BOTH, "change the default instead");
    undo(&app, &taken);
    is_here(&app, WORK, BOTH, "undo");
    is_here(&app, DEFAULTS, HERE, "undo of the defaults");

    let deleted = delete(&app, WORK);
    profiles::restore_stored(&app, &deleted).expect("back");
    is_here(&app, WORK, BOTH, "a deleted profile back");
    let_in(&app);
    is_here(&app, WORK, BOTH, "the link");
}

/// Whether the file is there or not, the switch due or not, the model
/// offered or not: the choice stays and its layer counts as done.
#[test]
fn nothing_the_server_says_replaces_a_choice_for_this_computer() {
    let offers: [&[&str]; 3] = [&ROOM, &ROOM[1..], &[]];
    let cases = [false, true].into_iter().flat_map(|due| {
        let of_files = [false, true].into_iter();
        of_files.flat_map(move |files| offers.map(|offer| (due, files, offer)))
    });
    for (id, other) in [(DEFAULTS, WORK), (WORK, DEFAULTS)] {
        let app = waiting();
        let_in(&app);
        choose_here(&app, id, BOTH);
        put_in_use(&app, id);
        for (due, files, offer) in cases.clone() {
            let map = listed(offer);
            let mut settings = app.settings();
            settings.server_model_switch_due = due;
            let told = format!("{id}, due {due}, files {files}, {offer:?}");
            let to_choose = model_to_choose(&settings, Some(&map), files);
            assert_eq!(to_choose, None, "{told}");
            profiles::switch_to(&mut settings, other, false).expect("in use");
            let moved = switch_others(&mut settings, Some(&map));
            assert!(!moved.contains(&id.to_string()), "{told}");
            let values = profiles::values_of(&settings, id).unwrap();
            assert_eq!(values.selected_model, chosen(BOTH), "{told}");
        }
    }
}

#[test]
fn only_the_very_first_sign_in_takes_a_place_whichever_server_comes_later() {
    for id in [DEFAULTS, WORK] {
        let app = on_this_computer();
        sign_in_to(&app, SERVERS[0]);
        let_in(&app);
        choose_here(&app, id, BOTH);
        // Another server, and back to the first one.
        for server in [1, 0, 1] {
            sign_in_to(&app, SERVERS[server]);
            let_in(&app);
            is_here(&app, id, BOTH, SERVERS[server]);
        }
    }
}

/// The rule for a choice without a place is as it was: another server moves it.
#[test]
fn a_choice_without_a_place_follows_a_second_server() {
    let app = waiting();
    let_in(&app);
    choose(&app, WORK, ALSO_HERE);
    choose_here(&app, HOME, ALSO_HERE);
    sign_in_to(&app, SERVERS[1]);
    let_in(&app);
    dictates_with(&app, WORK, SERVER);
    is_here(&app, HOME, ALSO_HERE, "beside it");
}

/// The offer is a wish for the server, but no first sign-in where there was
/// one before.
#[test]
fn a_sign_in_from_the_offer_takes_no_place_either_after_an_earlier_one() {
    for server in SERVERS {
        let app = waiting();
        let_in(&app);
        choose_here(&app, WORK, BOTH);
        choose(&app, HOME, ALSO_HERE);
        change(&app, |s| {
            crate::server_offer::seen(s);
            Ok(())
        });
        sign_in_to(&app, server);
        let_in(&app);
        is_here(&app, WORK, BOTH, server);
        dictates_with(&app, HOME, SERVER);
    }
    // Without one the offer's is the first, and takes it.
    let app = on_this_computer();
    choose_here(&app, WORK, BOTH);
    change(&app, |s| {
        crate::server_offer::seen(s);
        Ok(())
    });
    sign_in(&app);
    let_in(&app);
    assert!(!stays_here(&model_of(&app, WORK)));
}

/// Takes `new` in the layer in use, which doesn't load; `meanwhile` happens
/// while it tries.
fn fails_to_load(app: &FakeApp, new: &str, meanwhile: impl FnOnce(&FakeApp)) {
    let mut replaced = None;
    change(app, |s| {
        replaced = Some(super::super::put_in_use(s, new, true));
        Ok(())
    });
    meanwhile(app);
    change(app, |s| {
        put_back(s, &replaced.expect("put in use"));
        Ok(())
    });
}

#[test]
fn a_choice_for_this_computer_that_does_not_load_is_not_given_back_to_the_server() {
    let own = "a-file-of-mine";
    for (before, new, after) in [
        (app_id(BOTH), chosen(BOTH), chosen(BOTH)),
        (app_id(BOTH), own.to_string(), own.to_string()),
        (String::new(), chosen(BOTH), chosen(BOTH)),
        // What ran only here before is back, as ever.
        (chosen(ALSO_HERE), chosen(BOTH), chosen(ALSO_HERE)),
        (own.to_string(), chosen(BOTH), own.to_string()),
        // And so is anything before a line of the server's.
        (chosen(BOTH), app_id(ALSO_SERVER), chosen(BOTH)),
        (app_id(BOTH), app_id(ALSO_SERVER), app_id(BOTH)),
    ] {
        let app = waiting();
        let_in(&app);
        put_in_use(&app, DEFAULTS);
        change(&app, |s| {
            let value = before.clone().into();
            set_by_person(s, &Scope::Defaults, "selected_model", value)
        });
        fails_to_load(&app, &new, link_opens);
        assert_eq!(model_of(&app, DEFAULTS), after, "{before} -> {new}");
    }
}

#[test]
fn it_stays_as_well_where_another_profile_is_in_use_by_then() {
    let app = waiting();
    let_in(&app);
    choose(&app, WORK, BOTH);
    choose(&app, HOME, BOTH);
    put_in_use(&app, WORK);
    fails_to_load(&app, &chosen(BOTH), |app| put_in_use(app, HOME));
    is_here(&app, WORK, BOTH, "the layer it was chosen in");
    dictates_with(&app, HOME, BOTH);
    let_in(&app);
    is_here(&app, WORK, BOTH, "after the link");
}

/// A sign-in to the server the settings name, as the app makes it.
fn sign_in_here(app: &FakeApp) {
    let address = app.settings().sharplight_address;
    sign_in_to(app, &address);
}

#[test]
fn after_a_reset_a_sign_in_that_outlasts_it_is_still_no_first_one() {
    for kept in [true, false] {
        let app = on_this_computer();
        sign_in_here(&app);
        let_in(&app);
        let backup = MemoryBackup::default();
        reset_all(&*app.settings_file(), &backup, 1, &|_| kept).expect("reset");
        assert_eq!(app.settings().signed_in_server.is_empty(), !kept);
        choose_here(&app, DEFAULTS, BOTH);
        sign_in_here(&app);
        let_in(&app);
        assert_eq!(stays_here(&model_of(&app, DEFAULTS)), kept);
    }
}

/// Reset before anybody had signed in, signed in, and then restored: what
/// comes back was chosen for this computer, and stays.
#[test]
fn a_restore_brings_a_choice_back_that_a_later_sign_in_leaves_alone() {
    let app = on_this_computer();
    choose_here(&app, DEFAULTS, BOTH);
    let backup = MemoryBackup::default();
    reset_all(&*app.settings_file(), &backup, 1, &|_| false).expect("reset");
    sign_in_here(&app);
    restore(&*app.settings_file(), &backup, &|_| true).expect("restored");
    is_here(&app, DEFAULTS, BOTH, "restored");
    sign_in_here(&app);
    sign_in_to(&app, SERVERS[1]);
    let_in(&app);
    is_here(&app, DEFAULTS, BOTH, "signed in again");
}

/// `yaml` as a version before the choice was noted in it wrote it.
fn older(yaml: &str) -> String {
    let lines = yaml.lines();
    let lines = lines.filter(|line| !line.contains("speech_model_chosen"));
    lines.map(|line| format!("{line}\n")).collect()
}

#[test]
fn an_older_profile_file_is_for_this_computer_where_its_model_is_here() {
    for due in [false, true] {
        for files in [false, true] {
            let app = waiting();
            if !due {
                let_in(&app);
            }
            choose(&app, WORK, BOTH);
            let yaml = older(&export(&app, WORK));
            // The defaults run the very model on the server.
            choose(&app, DEFAULTS, BOTH);
            let shown = preview(&yaml, &app.settings()).expect("a preview");
            let id = import_beside(
                &app,
                &yaml,
                None,
                KeyConflictChoice::Keep,
                &shown.needs_consent,
                1_795_300_000_777,
                &|model| files && model == app_id(BOTH),
            )
            .expect("imported")
            .profile
            .expect("a profile")
            .id;
            let_in(&app);
            if files {
                is_here(&app, &id, BOTH, "older file");
            } else {
                dictates_with(&app, &id, BOTH);
            }
        }
    }
}

/// A file of this version says what it means, whatever lies here.
#[test]
fn a_profile_file_of_this_version_keeps_the_server_s_line() {
    let app = waiting();
    let_in(&app);
    choose(&app, WORK, BOTH);
    let yaml = export(&app, WORK);
    let shown = preview(&yaml, &app.settings()).expect("a preview");
    let (keep, consent) = (KeyConflictChoice::Keep, &shown.needs_consent);
    let come = import_beside(&app, &yaml, None, keep, consent, 9, &|_| true)
        .expect("imported")
        .profile
        .expect("a profile");
    dictates_with(&app, &come.id, BOTH);
}

/// A file of the person's own: no server knows it, so taking it is taking
/// this computer, although its id names no place.
const OWN: &str = "my-canary";

fn sign_in_beside_own(app: &FakeApp, address: &str) {
    change(app, |s| {
        signed_in(s, address, &[app_id(HERE), OWN.to_string()]);
        Ok(())
    });
}

/// As a choice for this computer: a second server, the way back to the first
/// one and the offer leave it, also where nobody noted whose choice it was (a
/// store from before the notes).
#[test]
fn a_file_of_the_persons_own_stays_through_every_later_sign_in() {
    for id in [DEFAULTS, WORK] {
        for (noted, offer) in [(true, false), (false, false), (true, true)] {
            let app = on_this_computer();
            sign_in_beside_own(&app, SERVERS[0]);
            let_in(&app);
            change(&app, |s| {
                set_by_person(s, &scope(id), "selected_model", OWN.into())
            });
            for server in [1, 0, 1] {
                change(&app, |s| {
                    if !noted {
                        s.speech_models_chosen_by_person.clear();
                    }
                    if offer {
                        crate::server_offer::seen(s);
                    }
                    Ok(())
                });
                sign_in_beside_own(&app, SERVERS[server]);
                let_in(&app);
                let told = format!("{id}, noted {noted}, offer {offer}, server {server}");
                assert_eq!(model_of(&app, id), OWN, "{told}");
            }
        }
    }
}

/// The very first sign-in moves it like everything chosen before, also where
/// a second one comes before the first server let the person in.
#[test]
fn the_very_first_sign_in_takes_a_file_of_the_persons_own_too() {
    for servers in [&SERVERS[..1], &SERVERS[..]] {
        let app = on_this_computer();
        change(&app, |s| {
            set_by_person(s, &Scope::Defaults, "selected_model", OWN.into())
        });
        for server in servers {
            sign_in_beside_own(&app, server);
        }
        let_in(&app);
        dictates_with(&app, DEFAULTS, SERVER);
    }
}

/// The tray's checked line picked once more while a switch is still due. It
/// stays due for good where the server writes one of the languages with no
/// model, and dictations go to the server all the same: its line is its line
/// then too.
#[test]
fn the_line_in_use_picked_once_more_keeps_its_place() {
    for (choice, offered, after) in [
        (app_id(BOTH), true, app_id(BOTH)),
        // Not let in yet: one line, and it transcribes here.
        (app_id(BOTH), false, chosen(BOTH)),
    ] {
        let app = waiting();
        change(&app, |s| {
            s.spoken_languages = languages(&["de", "xx"]);
            s.selected_model = choice.clone();
            Ok(())
        });
        link_opens(&app);
        assert!(app.settings().server_model_switch_due, "no model writes xx");
        change(&app, |s| {
            confirmed_by_person(s, &choice, offered, true);
            Ok(())
        });
        assert_eq!(app.settings().selected_model, after, "{choice} {offered}");
        let note = app.settings().speech_models_chosen_by_person;
        assert_eq!(note.get(DEFAULTS), Some(&after), "{choice} {offered}");
    }
}
