//! After a sign-in the switch to the server's model is due in every layer
//! (the defaults and each profile with a model of its own) and done in each
//! by itself, and what the person chose since stays wherever it goes: into
//! a copy, a file, the defaults, and back with "Undo". Every change is
//! stored as the app stores it.

use super::tests::{app_id, languages, listed, on_the_server, ROOM};
use super::*;
use crate::fake_app::FakeApp;
use crate::profile_layers::taken_back::{take_all_back, TakenValues};
use crate::profile_layers::{self, Scope};
use crate::profile_transfer::{export_text, import_beside, preview, KeyConflictChoice};
use crate::profiles::{self, DeletedProfile, DEFAULT_PROFILE_ID};
use crate::settings::{self, system_platform};
use crate::settings_access::{self, SettingsAccess as _};
use crate::workflow::stored::MadeBy;

const DEFAULTS: &str = DEFAULT_PROFILE_ID;
const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";

/// Two speech models of this computer's, with files here, that the server
/// doesn't offer.
const HERE: &str = "parakeet-tdt-0.6b-v3";
const ALSO_HERE: &str = "whisper-large-v3-turbo";
/// The model the server writes German with, and another one it offers.
const SERVER: &str = "parakeet-ultra";
const ALSO_SERVER: &str = "Qwen3-ASR-1.7B";

fn scope(id: &str) -> Scope {
    match id {
        DEFAULTS => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

fn change(app: &FakeApp, change: impl FnOnce(&mut AppSettings) -> Result<(), String>) {
    settings_access::update(app, change).expect("stored");
}

/// The page Models' click on `model` in layer `id`.
fn choose(app: &FakeApp, id: &str, model: &str) {
    let value = serde_json::Value::String(app_id(model));
    change(app, |s| {
        set_by_person(s, &scope(id), "selected_model", value)
    });
}

fn put_in_use(app: &FakeApp, id: &str) {
    change(app, |s| profiles::switch_to(s, id, false).map(|_| ()));
}

/// Signs in to the server these tests use: a first time, or again.
fn sign_in(app: &FakeApp) {
    sign_in_to(app, SERVERS[0]);
}

const SERVERS: [&str; 2] = ["https://api.one.test", "https://api.two.test"];

fn sign_in_to(app: &FakeApp, address: &str) {
    change(app, |s| {
        signed_in(s, address, &[app_id(HERE), app_id(ALSO_HERE)]);
        Ok(())
    });
}

fn has_files(model: &str) -> bool {
    [app_id(HERE), app_id(ALSO_HERE)].contains(&model.to_string())
}

/// The link to the server opens, or changes: what the app does then
/// (`server_model_choice::choose_now` of the app).
fn link_opens(app: &FakeApp) {
    link_opens_with(app, &listed(&ROOM));
}

fn link_opens_with(app: &FakeApp, map: &SpeechModelMap) {
    change(app, |s| {
        switch_others(s, Some(map));
        Ok(())
    });
    let settings = app.settings();
    let files = has_files(&settings.selected_model);
    let put_in_use_by_app = |s: &mut AppSettings, model: &str| super::put_in_use(s, model, false);
    if let Some(model) = model_to_choose(&settings, Some(map), files) {
        change(app, |s| {
            put_in_use_by_app(s, &model);
            Ok(())
        });
    }
    change(app, |s| {
        if switch_settled(s, Some(map)) {
            s.server_model_switch_due = false;
        }
        Ok(())
    });
}

/// Puts each layer in use once, the link opening again in each.
fn use_each(app: &FakeApp) {
    let mut ids: Vec<String> = app
        .settings()
        .profiles
        .iter()
        .map(|p| p.id.clone())
        .collect();
    ids.push(DEFAULTS.to_string());
    for id in ids {
        put_in_use(app, &id);
        link_opens(app);
    }
}

fn model_of(app: &FakeApp, id: &str) -> String {
    profiles::values_of(&app.settings(), id)
        .expect("the layer")
        .selected_model
}

fn dictates_with(app: &FakeApp, id: &str, model: &str) {
    assert_eq!(model_of(app, id), app_id(model), "{id}");
}

/// A change that takes values away, with what "Undo" gets.
fn taking(
    app: &FakeApp,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> TakenValues {
    let (before, after) = settings_access::update(app, change).expect("stored");
    let taken = TakenValues::between(&before, &after, &[], system_platform());
    // Through the window and back.
    serde_json::from_value(serde_json::to_value(taken).unwrap()).unwrap()
}

fn undo(app: &FakeApp, taken: &TakenValues) {
    let taken = [taken.clone()];
    settings::update_made(&*app.settings_file(), MadeBy::TakenBack, |s| {
        take_all_back(s, &taken, &[], system_platform())
    })
    .expect("taken back");
}

fn adopt(app: &FakeApp, id: &str) -> TakenValues {
    taking(app, |s| {
        profile_layers::adopt_as_default(s, id, "selected_model")
    })
}

fn reset(app: &FakeApp, id: &str) -> TakenValues {
    taking(app, |s| {
        profile_layers::reset_values(s, id, &["selected_model".to_string()])
    })
}

fn hold(app: &FakeApp, id: &str) {
    change(app, |s| profile_layers::hold_value(s, id, "selected_model"));
}

fn duplicate(app: &FakeApp, id: &str, now: i64) -> String {
    let mut copy = None;
    change(app, |s| {
        copy = Some(profiles::duplicate(s, id, "Copy", now)?.id);
        Ok(())
    });
    copy.expect("a copy")
}

fn delete(app: &FakeApp, id: &str) -> DeletedProfile {
    let deleted = profiles::delete_stored(app, id, &[]).expect("deleted");
    serde_json::from_value(serde_json::to_value(deleted).unwrap()).unwrap()
}

fn import(app: &FakeApp, yaml: &str) -> String {
    let shown = preview(yaml, &app.settings()).expect("a preview");
    let (keep, consent) = (KeyConflictChoice::Keep, &shown.needs_consent);
    import_beside(
        app,
        yaml,
        None,
        keep,
        consent,
        1_795_300_000_777,
        &has_files,
    )
    .expect("imported")
    .profile
    .expect("a profile")
    .id
}

fn export(app: &FakeApp, id: &str) -> String {
    export_text(&app.settings(), id, None).expect("exported")
}

/// A person who dictated on this computer with a model nobody noted as
/// theirs, in the defaults and in Work and Home, which follow them; nobody
/// signed in yet.
fn on_this_computer() -> FakeApp {
    let mut settings = on_the_server(&["de"], &app_id(HERE));
    profiles::ensure_profiles(&mut settings);
    for (id, name) in [(WORK, "Work"), (HOME, "Home")] {
        let profile = profiles::profile_for_test(&settings, id, name, |_| {});
        settings.profiles.push(profile);
    }
    let app = FakeApp::with(&settings);
    assert!(!app.settings().server_model_switch_due);
    app
}

/// The same person, signed in and waiting for the server to let them in.
fn waiting() -> FakeApp {
    let app = on_this_computer();
    sign_in(&app);
    app
}

#[test]
fn a_copy_of_a_profile_keeps_the_choice_made_in_the_original() {
    let app = waiting();
    choose(&app, WORK, HERE);
    put_in_use(&app, WORK);
    let copy = duplicate(&app, WORK, 5);
    // The copy comes into use before the defaults have moved.
    for id in [WORK, copy.as_str()] {
        put_in_use(&app, id);
        link_opens(&app);
        dictates_with(&app, id, HERE);
    }
    use_each(&app);
    dictates_with(&app, WORK, HERE);
    dictates_with(&app, &copy, HERE);
    dictates_with(&app, DEFAULTS, SERVER);
}

#[test]
fn a_choice_given_to_the_defaults_stays_there() {
    let app = waiting();
    choose(&app, WORK, ALSO_HERE);
    adopt(&app, WORK);
    use_each(&app);
    for id in [DEFAULTS, WORK, HOME] {
        dictates_with(&app, id, ALSO_HERE);
    }
}

#[test]
fn a_model_held_as_a_profile_s_own_stays() {
    let app = waiting();
    hold(&app, WORK);
    use_each(&app);
    dictates_with(&app, WORK, HERE);
    dictates_with(&app, DEFAULTS, SERVER);
}

#[test]
fn a_choice_in_the_profile_in_use_leaves_the_others_to_the_server() {
    let app = waiting();
    put_in_use(&app, WORK);
    choose(&app, WORK, HERE);
    use_each(&app);
    dictates_with(&app, WORK, HERE);
    dictates_with(&app, DEFAULTS, SERVER);
    dictates_with(&app, HOME, SERVER);
}

#[test]
fn a_choice_in_the_defaults_in_use_leaves_a_profile_with_an_older_one_to_the_server() {
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    choose(&app, DEFAULTS, HERE);
    use_each(&app);
    dictates_with(&app, DEFAULTS, HERE);
    dictates_with(&app, WORK, SERVER);
}

/// A profile used for an application is never the one in use.
#[test]
fn a_profile_nobody_puts_in_use_moves_to_the_server_too() {
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    link_opens(&app);
    dictates_with(&app, DEFAULTS, SERVER);
    dictates_with(&app, WORK, SERVER);
}

#[test]
fn a_file_carries_the_choice_and_that_nobody_made_one() {
    for chosen in [true, false] {
        let app = on_this_computer();
        choose(&app, WORK, ALSO_HERE);
        sign_in(&app);
        if chosen {
            choose(&app, WORK, ALSO_HERE);
        }
        let yaml = export(&app, WORK);
        let imported = import(&app, &yaml);
        use_each(&app);
        let model = if chosen { ALSO_HERE } else { SERVER };
        dictates_with(&app, &imported, model);
    }
}

#[test]
fn an_imported_choice_the_defaults_happen_to_share_stays_when_they_move() {
    let app = waiting();
    choose(&app, WORK, HERE);
    let imported = import(&app, &export(&app, WORK));
    use_each(&app);
    dictates_with(&app, DEFAULTS, SERVER);
    dictates_with(&app, &imported, HERE);
}

/// Nobody knows whose choice the model of a file from before was: where its
/// files are here, the sound stays on this computer.
#[test]
fn a_model_of_a_file_from_before_stays() {
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    let yaml = export(&app, WORK);
    let from_before: String = yaml
        .lines()
        .filter(|line| !line.contains("speech_model_chosen"))
        .map(|line| format!("{line}\n"))
        .collect();
    let imported = import(&app, &from_before);
    use_each(&app);
    let here = crate::model_choice::on_this_computer(&app_id(ALSO_HERE));
    assert_eq!(model_of(&app, &imported), here);
    dictates_with(&app, WORK, SERVER);
}

#[test]
fn undo_brings_a_choice_back_as_one() {
    // Work's own value, reset to the defaults and back.
    let app = waiting();
    choose(&app, WORK, ALSO_HERE);
    let taken = reset(&app, WORK);
    dictates_with(&app, WORK, HERE);
    link_opens(&app);
    dictates_with(&app, WORK, SERVER);
    undo(&app, &taken);
    use_each(&app);
    dictates_with(&app, WORK, ALSO_HERE);

    // The defaults', replaced by Work's and back.
    let app = waiting();
    choose(&app, DEFAULTS, HERE);
    choose(&app, WORK, ALSO_HERE);
    let taken = adopt(&app, WORK);
    undo(&app, &taken);
    use_each(&app);
    dictates_with(&app, DEFAULTS, HERE);
    dictates_with(&app, WORK, ALSO_HERE);

    // The whole profile.
    let app = waiting();
    choose(&app, WORK, ALSO_HERE);
    let deleted = delete(&app, WORK);
    link_opens(&app);
    profiles::restore_stored(&app, &deleted).expect("back");
    use_each(&app);
    dictates_with(&app, WORK, ALSO_HERE);
}

#[test]
fn undo_brings_back_what_nobody_chose_as_that() {
    // The defaults had a model nobody chose, and the switch was due.
    let app = waiting();
    choose(&app, WORK, HERE);
    let taken = adopt(&app, WORK);
    link_opens(&app);
    dictates_with(&app, DEFAULTS, HERE);
    undo(&app, &taken);
    use_each(&app);
    dictates_with(&app, DEFAULTS, SERVER);
    dictates_with(&app, WORK, HERE);

    // Work's older model is back after the switch was done everywhere else.
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    let taken = reset(&app, WORK);
    link_opens(&app);
    undo(&app, &taken);
    use_each(&app);
    dictates_with(&app, WORK, SERVER);

    // And so is the whole profile.
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    let deleted = delete(&app, WORK);
    link_opens(&app);
    profiles::restore_stored(&app, &deleted).expect("back");
    use_each(&app);
    dictates_with(&app, WORK, SERVER);
}

#[test]
fn a_model_under_another_name_is_the_person_s_still() {
    let app = waiting();
    choose(&app, WORK, HERE);
    change(&app, |s| {
        crate::selected_model::rename(s, &app_id(HERE), &app_id(ALSO_HERE));
        Ok(())
    });
    use_each(&app);
    // A file of the person's own, now a model of the catalog, is this
    // computer's (`model_choice`).
    let here = crate::model_choice::on_this_computer(&app_id(ALSO_HERE));
    assert_eq!(model_of(&app, WORK), here);
}

/// The server writes no Japanese: Work waits, the others are done, and
/// nobody asks about them again.
#[test]
fn a_profile_the_server_has_no_model_for_waits_alone() {
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    change(&app, |s| {
        let value = serde_json::json!(languages(&["ja"]));
        profile_layers::set_value(s, &scope(WORK), "spoken_languages", value)
    });
    sign_in(&app);
    let without_japanese = listed(&[SERVER]);
    link_opens_with(&app, &without_japanese);
    dictates_with(&app, WORK, ALSO_HERE);
    dictates_with(&app, DEFAULTS, SERVER);
    // Chosen while Work still waits: it stays.
    choose(&app, DEFAULTS, HERE);
    link_opens(&app);
    dictates_with(&app, WORK, ALSO_SERVER);
    dictates_with(&app, DEFAULTS, HERE);
    assert!(!app.settings().server_model_switch_due);
}

/// A server's model chosen while the switch is due stays too, though it
/// lacks a language, and one chosen before the sign-in gives way.
#[test]
fn a_server_s_model_chosen_since_the_sign_in_stays_though_it_lacks_a_language() {
    for before in [true, false] {
        let app = on_this_computer();
        // A profile that keeps the switch due whatever the defaults do.
        choose(&app, WORK, ALSO_HERE);
        change(&app, |s| {
            s.spoken_languages = languages(&["ja"]);
            Ok(())
        });
        if before {
            choose(&app, DEFAULTS, SERVER);
        }
        sign_in(&app);
        if !before {
            choose(&app, DEFAULTS, SERVER);
        }
        link_opens(&app);
        dictates_with(&app, DEFAULTS, if before { ALSO_SERVER } else { SERVER });
        dictates_with(&app, WORK, ALSO_SERVER);
    }
}

/// The model is loaded after the settings hold it, which may take seconds.
#[test]
fn a_link_that_opens_while_a_chosen_model_loads_leaves_it() {
    let app = waiting();
    let mut replaced = None;
    change(&app, |s| {
        replaced = Some(super::put_in_use(s, &app_id(ALSO_HERE), true));
        Ok(())
    });
    link_opens(&app);
    dictates_with(&app, DEFAULTS, ALSO_HERE);
    // It loads, or it doesn't and the one from before is back, whose switch
    // is due as it was.
    change(&app, |s| {
        super::put_back(s, &replaced.expect("one before"));
        Ok(())
    });
    dictates_with(&app, DEFAULTS, HERE);
    link_opens(&app);
    dictates_with(&app, DEFAULTS, SERVER);
}

#[test]
fn a_model_that_does_not_load_takes_no_later_choice_back() {
    let app = waiting();
    let mut replaced = None;
    change(&app, |s| {
        replaced = Some(super::put_in_use(s, &app_id(ALSO_SERVER), true));
        Ok(())
    });
    choose(&app, DEFAULTS, ALSO_HERE);
    change(&app, |s| {
        super::put_back(s, &replaced.expect("one before"));
        Ok(())
    });
    link_opens(&app);
    dictates_with(&app, DEFAULTS, ALSO_HERE);
}

/// The store says who chose, also after a restart while the switch is due.
/// One an older version wrote says it of nobody: `signed_in_again.rs`.
#[test]
fn a_restart_while_the_switch_is_due_keeps_who_chose() {
    let app = on_this_computer();
    choose(&app, WORK, ALSO_HERE);
    sign_in(&app);
    choose(&app, HOME, ALSO_HERE);
    let stored = serde_json::to_value(app.settings()).unwrap();
    let again = FakeApp::with(&serde_json::from_value(stored).unwrap());
    link_opens(&again);
    dictates_with(&again, DEFAULTS, SERVER);
    dictates_with(&again, WORK, SERVER);
    dictates_with(&again, HOME, ALSO_HERE);
}

mod mid_dictation;
mod offers_and_loads;
mod place_kept;
mod places;
mod sequences;
mod signed_in_again;
