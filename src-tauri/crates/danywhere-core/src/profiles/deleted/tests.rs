//! Each test compares everything the settings hold, and what is kept of the
//! workflows beside them, with what it was before the deleting.

use serde_json::{json, Value};

use super::*;
use crate::fake_app::FakeApp;
use crate::machinery::testing::MachineryCall;
use crate::profile_layers::{taken_back, Scope, LIST_FIELDS};
use crate::settings::secrets::{self, WindowMarks, STORED_SECRET};
use crate::settings_access::update;
use crate::tray_state::TrayIconState;

mod any_order;
mod never_deleted;

use any_order::held;
use never_deleted::differing;

const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";
const PLAY: &str = "profile_1795300000003";

fn scope(id: &str) -> Scope {
    match id {
        DEFAULT_PROFILE_ID => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    }
}

fn set(s: &mut AppSettings, id: &str, field: &str, value: Value) {
    profile_layers::set_value(s, &scope(id), field, value).unwrap();
}

fn set_entry(s: &mut AppSettings, id: &str, field: &str, entry: &str, value: Value) {
    profile_layers::set_entry(s, &scope(id), field, entry, value).unwrap();
}

fn list(id: &str, words: &[&str]) -> Value {
    json!({ "id": id, "name": id, "words": words })
}

fn prompt(id: &str) -> Value {
    json!({ "id": id, "name": id, "prompt": format!("Do {id}.") })
}

/// The defaults (in use) with a list and two prompts, and three profiles:
/// Work with values, lists, a key, a shortcut and applications of its own,
/// Home and Play that follow the defaults.
fn stored() -> AppSettings {
    let mut s = crate::settings::get_default_settings();
    s.post_process_prompts =
        serde_json::from_value(json!([prompt("a"), prompt("b"), prompt("c")])).unwrap();
    super::super::ensure_profiles(&mut s);
    set_entry(
        &mut s,
        DEFAULT_PROFILE_ID,
        "word_lists",
        "names",
        list("names", &["Sayuri"]),
    );
    set_entry(
        &mut s,
        DEFAULT_PROFILE_ID,
        "word_lists",
        "code",
        list("code", &["Rust"]),
    );
    for (id, name) in [(WORK, "Work"), (HOME, "Home"), (PLAY, "Play")] {
        let mut values = super::super::default_values(&s);
        values.workflow = None;
        s.profiles.push(Profile::new(id, name, values));
    }
    set(&mut s, WORK, "selected_language", json!("de"));
    set(&mut s, WORK, "audio_feedback_volume", json!(0.3));
    set(
        &mut s,
        WORK,
        "post_process_prompt_order",
        json!([{ "id": "c", "active": true }, { "id": "a", "active": false }, { "id": "b", "active": true }]),
    );
    set_entry(&mut s, WORK, "word_lists", "work", list("work", &["Graz"]));
    profile_layers::remove_entry(&mut s, &scope(WORK), "word_lists", "names").unwrap();
    set_entry(
        &mut s,
        WORK,
        "post_process_api_keys",
        "openai",
        json!("sk-of-work"),
    );
    set_entry(
        &mut s,
        WORK,
        "hold_keys",
        "mine",
        json!({ "id": "mine", "name": "", "shortcut": "f13", "append_text": "" }),
    );
    crate::app_profiles::set_apps(&mut s, WORK, vec!["com.apple.mail".into(), "slack".into()])
        .unwrap();
    s
}

fn app() -> FakeApp {
    let app = FakeApp::with(&stored());
    // Settled, as every start leaves them.
    change(&app, |_| ());
    app.machinery.take();
    app.surface.take();
    app
}

fn change(app: &FakeApp, change: impl FnOnce(&mut AppSettings)) {
    update(app, |s| {
        change(s);
        Ok(())
    })
    .unwrap();
}

fn all(app: &FakeApp) -> (Value, Option<Value>) {
    (
        serde_json::to_value(app.settings()).unwrap(),
        app.file.kept(),
    )
}

fn delete(app: &FakeApp, id: &str) -> DeletedProfile {
    delete_stored(app, id, &[]).unwrap()
}

fn undo(app: &FakeApp, deleted: &DeletedProfile) -> RestoredProfile {
    restore_stored(app, deleted).unwrap()
}

fn work(app: &FakeApp) -> Option<Profile> {
    let profiles = app.settings().profiles;
    profiles.into_iter().find(|profile| profile.id == WORK)
}

fn names(app: &FakeApp) -> Vec<String> {
    let profiles = app.settings().profiles;
    profiles.into_iter().map(|profile| profile.name).collect()
}

/// `deleted` as the window gets it and hands it back.
fn through_the_window(deleted: &DeletedProfile, marks: &WindowMarks) -> DeletedProfile {
    let mut shown = deleted.clone();
    secrets::hide_in_profile(&mut shown.profile, marks);
    let text = serde_json::to_string(&shown).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_deleted_profile_comes_back_with_everything_and_at_its_place() {
    for id in [WORK, HOME, PLAY] {
        let app = app();
        let before = all(&app);
        let deleted = delete(&app, id);
        assert_ne!(all(&app), before, "{id}");
        undo(&app, &deleted);
        assert_eq!(all(&app), before, "{id}");
        // Asked twice, nothing changes.
        undo(&app, &deleted);
        assert_eq!(all(&app), before, "{id}");
    }
}

#[test]
fn the_window_gets_no_key_and_undo_brings_the_key_back() {
    let app = app();
    let before = all(&app);
    let deleted = delete(&app, WORK);
    let marks = WindowMarks::new();
    let back = through_the_window(&deleted, &marks);
    let shown = serde_json::to_string(&back).unwrap();
    assert!(!shown.contains("sk-of-work") && shown.contains(STORED_SECRET));
    change(&app, |s| {
        secrets::change_keeping_secrets(s, &marks, |s| {
            restore(s, &back, false);
            Ok(())
        })
        .unwrap();
    });
    assert_eq!(all(&app).0, before.0);
}

#[test]
fn the_profile_in_use_is_in_use_again_with_what_goes_with_it() {
    let app = app();
    crate::profiles::switch_stored(&app, WORK).unwrap();
    let before = all(&app);
    let deleted = delete(&app, WORK);
    assert_eq!(app.settings().active_profile_id, DEFAULT_PROFILE_ID);
    assert_ne!(app.settings().selected_language, "de");
    app.machinery.take();
    let restored = undo(&app, &deleted);
    assert!(!restored.waits_for_dictation);
    assert_eq!(all(&app), before);
    let calls = app.machinery.take();
    let registers = |call: &MachineryCall| matches!(call, MachineryCall::SyncProfileShortcuts(..));
    assert!(calls.iter().any(registers));
}

#[test]
fn another_profile_chosen_meanwhile_stays_in_use() {
    let app = app();
    crate::profiles::switch_stored(&app, WORK).unwrap();
    let deleted = delete(&app, WORK);
    crate::profiles::switch_stored(&app, HOME).unwrap();
    assert!(!undo(&app, &deleted).waits_for_dictation);
    assert_eq!(app.settings().active_profile_id, HOME);
    assert!(work(&app).is_some());
}

#[test]
fn a_profile_not_in_use_doesn_t_come_into_use() {
    let app = app();
    let deleted = delete(&app, WORK);
    undo(&app, &deleted);
    assert!(work(&app).is_some());
    assert_eq!(app.settings().active_profile_id, DEFAULT_PROFILE_ID);
}

#[test]
fn while_a_dictation_runs_it_comes_back_and_isn_t_put_in_use() {
    let app = app();
    crate::profiles::switch_stored(&app, WORK).unwrap();
    app.surface.set_phase(TrayIconState::Recording);
    assert!(delete_stored(&app, WORK, &[]).is_err());
    assert!(work(&app).is_some());
    app.surface.set_phase(TrayIconState::Idle);
    let before = work(&app);
    let deleted = delete(&app, WORK);
    app.surface.set_phase(TrayIconState::Recording);
    assert!(undo(&app, &deleted).waits_for_dictation);
    assert_eq!(work(&app), before);
    assert_eq!(app.settings().active_profile_id, DEFAULT_PROFILE_ID);
}

#[test]
fn a_dictation_that_runs_with_it_keeps_its_values() {
    let app = app();
    let start = crate::app_profiles::choose_at_start(&app.settings(), Some("com.apple.mail"));
    let current = crate::app_profiles::CurrentDictation::default();
    current.set(start.own);
    app.surface.set_phase(TrayIconState::Recording);
    let deleted = delete(&app, WORK);
    let language = || current.settings(&app.settings()).selected_language;
    assert_eq!(language(), "de");
    undo(&app, &deleted);
    assert_eq!(language(), "de");
}

#[test]
fn what_was_changed_meanwhile_stays_and_what_it_followed_follows() {
    let app = app();
    let deleted = delete(&app, WORK);
    change(&app, |s| {
        set(s, DEFAULT_PROFILE_ID, "sound_theme", json!("pop"));
        set(s, DEFAULT_PROFILE_ID, "selected_language", json!("fr"));
        set(s, HOME, "selected_language", json!("es"));
        set_entry(
            s,
            DEFAULT_PROFILE_ID,
            "word_lists",
            "new",
            list("new", &["Wien"]),
        );
    });
    undo(&app, &deleted);
    let back = work(&app).unwrap();
    let theme = serde_json::to_value(back.values.sound_theme).unwrap();
    assert_eq!(theme, json!("pop"), "it follows the defaults");
    assert_eq!(back.values.selected_language, "de", "its own");
    let lists = back.values.word_lists.iter().map(|l| l.id.as_str());
    assert_eq!(lists.collect::<Vec<_>>(), ["code", "new", "work"]);
    let home = &app.settings().profiles[1];
    assert_eq!(home.values.selected_language, "es");
}

#[test]
fn an_application_and_a_name_taken_meanwhile_stay_with_the_other_profile() {
    let app = app();
    let deleted = delete(&app, WORK);
    change(&app, |s| {
        crate::app_profiles::set_apps(s, HOME, vec!["slack".into()]).unwrap();
        crate::profiles::rename(s, PLAY, "Work").unwrap();
    });
    undo(&app, &deleted);
    assert_eq!(names(&app), ["Work (2)", "Home", "Work"]);
    assert_eq!(work(&app).unwrap().apps, ["com.apple.mail"]);
    assert_eq!(app.settings().profiles[1].apps, ["slack"]);
}

#[test]
fn several_come_back_to_their_places_in_every_order() {
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let app = app();
        let before = all(&app);
        let mut earlier = Vec::new();
        let deleted = [HOME, WORK, PLAY].map(|id| {
            let deleted = delete_stored(&app, id, &earlier).unwrap();
            earlier = deleted.order.clone();
            deleted
        });
        assert!(names(&app).is_empty());
        for index in order {
            undo(&app, &deleted[index]);
        }
        assert_eq!(all(&app), before, "{order:?}");
    }
}

#[test]
fn its_prompts_come_back_as_they_were_also_one_deleted_and_brought_back() {
    let order = |app: &FakeApp| {
        let order = work(app).unwrap().values.post_process_prompt_order;
        let sign = |active| if active { '+' } else { '-' };
        let told = order.iter().map(|e| format!("{}{}", sign(e.active), e.id));
        told.collect::<Vec<_>>().join(" ")
    };
    let app = app();
    assert_eq!(order(&app), "+c -a +b");
    // The prompt goes first and comes back while the profile is gone.
    let mut gone = None;
    change(&app, |s| {
        gone = crate::prompt_library::delete(s, "b", None).ok()
    });
    let gone = gone.unwrap();
    let mut deleted = delete(&app, WORK);
    deleted.prompts = gone.before.profiles[WORK].clone();
    change(&app, |s| crate::prompt_library::restore(s, &gone));
    undo(&app, &deleted);
    assert_eq!(order(&app), "+c -a +b");
    // One that stays deleted leaves nothing.
    change(&app, |s| gone_for_good(s, "b"));
    let mut deleted = delete(&app, WORK);
    deleted.prompts = gone.before.profiles[WORK].clone();
    undo(&app, &deleted);
    assert_eq!(order(&app), "+c -a");
}

/// "Change the Default Instead" gives the defaults Work's language and key,
/// Work is deleted, and both come back in either order: each is its own again.
#[test]
fn what_it_gave_the_defaults_is_its_own_again_whichever_comes_back_first() {
    let platform = settings::system_platform();
    for profile_first in [false, true] {
        let app = app();
        let before = all(&app);
        let mut given = Vec::new();
        for (field, entry) in [
            ("selected_language", None),
            ("post_process_api_keys", Some("openai")),
        ] {
            let (was, is) = update(&app, |s| match entry {
                Some(entry) => taken_back::adopt_entry_as_default(s, WORK, field, entry),
                None => profile_layers::adopt_as_default(s, WORK, field),
            })
            .unwrap();
            given.push(TakenValues::between(&was, &is, &[], platform));
        }
        let mut deleted = delete(&app, WORK);
        if profile_first {
            undo(&app, &deleted);
        }
        change(&app, |s| {
            for taken in given.iter().rev() {
                profile_layers::taken_back::take_back(s, taken, &[], platform).unwrap();
            }
        });
        if !profile_first {
            deleted.taken = given.into_iter().rev().collect();
            undo(&app, &deleted);
        }
        assert_eq!(all(&app).0, before.0, "{profile_first}");
    }
}

/// Work's own values of the switch of the names' check and of a hold
/// shortcut of the defaults, beside Home, which follows them there with a
/// workflow a person changed.
fn beside_changed_workflow() -> FakeApp {
    let app = app();
    let key = |shortcut: &str| json!({ "id": "both", "name": "", "shortcut": shortcut });
    change(&app, |s| {
        set(s, DEFAULT_PROFILE_ID, "word_list_llm_check", json!(false));
        set(s, WORK, "word_list_llm_check", json!(true));
        set_entry(s, DEFAULT_PROFILE_ID, "hold_keys", "both", key("f14"));
        set_entry(s, WORK, "hold_keys", "both", key("f15"));
    });
    change(&app, |s| {
        let edit = json!({ "op": "set_hold_ms", "ms": 450 });
        let platform = settings::system_platform();
        crate::workflow::page::edit(s, &scope(HOME), &edit, platform).unwrap();
    });
    app
}

/// "Change the Default Instead" for Work's `field`, or its `entry` there.
fn give_the_defaults(app: &FakeApp, field: &str, entry: Option<&str>) -> TakenValues {
    let (was, is) = update(app, |s| match entry {
        Some(entry) => taken_back::adopt_entry_as_default(s, WORK, field, entry),
        None => profile_layers::adopt_as_default(s, WORK, field),
    })
    .unwrap();
    TakenValues::between(&was, &is, &[], settings::system_platform())
}

fn take_back(app: &FakeApp, taken: &TakenValues) {
    let platform = settings::system_platform();
    change(app, |s| {
        taken_back::take_back(s, taken, &[], platform).unwrap()
    });
}

const GIVEN: [(&str, Option<&str>); 2] =
    [("word_list_llm_check", None), ("hold_keys", Some("both"))];

/// The defaults get Work's value, Home is deleted beside them, they get
/// theirs back, and Home comes back last.
#[test]
fn it_follows_defaults_taken_back_while_it_was_gone_as_it_did_before() {
    for (field, entry) in GIVEN {
        let app = beside_changed_workflow();
        let before = held(&app.settings());
        let taken = give_the_defaults(&app, field, entry);
        let mut deleted = delete(&app, HOME);
        take_back(&app, &taken);
        deleted.taken = vec![taken];
        undo(&app, &deleted);
        assert_eq!(
            differing("", &held(&app.settings()), &before),
            [""; 0],
            "{field}"
        );
    }
}

/// Home is deleted, the defaults get Work's value, Home comes back beside
/// them, and they get theirs back last.
#[test]
fn it_follows_defaults_taken_back_once_it_is_there_again_as_it_did_before() {
    for (field, entry) in GIVEN {
        let app = beside_changed_workflow();
        let before = held(&app.settings());
        let deleted = delete(&app, HOME);
        let mut taken = give_the_defaults(&app, field, entry);
        taken.held = undo(&app, &deleted).held;
        take_back(&app, &taken);
        assert_eq!(
            differing("", &held(&app.settings()), &before),
            [""; 0],
            "{field}"
        );
    }
}

/// Its workflow was changed only beside the shortcut the defaults had got
/// from Work: without that it would be another one, so Home keeps both.
#[test]
fn a_workflow_changed_beside_a_default_taken_back_since_is_not_lost() {
    let app = app();
    let taken = give_the_defaults(&app, "hold_keys", Some("mine"));
    change(&app, |s| {
        let edit = json!({ "op": "set_hold_ms", "ms": 450 });
        let platform = settings::system_platform();
        crate::workflow::page::edit(s, &scope(HOME), &edit, platform).unwrap();
    });
    let home = |app: &FakeApp| {
        let profiles = app.settings().profiles;
        profiles.into_iter().find(|p| p.id == HOME).unwrap()
    };
    let before = home(&app);
    let mut deleted = delete(&app, HOME);
    take_back(&app, &taken);
    deleted.taken = vec![taken];
    undo(&app, &deleted);
    let now = home(&app);
    assert_eq!(now.values.workflow, before.values.workflow);
    assert!(now.own_entries["hold_keys"].own.contains("mine"));
}

/// The defaults got a shortcut meanwhile that Home has too, which now comes
/// first in its list: its workflow does the same beside it, and stays.
#[test]
fn a_changed_workflow_comes_back_beside_its_shortcuts_in_another_order() {
    let app = app();
    let key = |id: &str, keys: &str| json!({ "id": id, "name": "", "shortcut": keys });
    change(&app, |s| {
        set_entry(s, HOME, "hold_keys", "first", key("first", "f14"));
        set_entry(s, HOME, "hold_keys", "second", key("second", "f15"));
    });
    change(&app, |s| {
        let edit = json!({ "op": "set_hold_ms", "ms": 450 });
        let platform = settings::system_platform();
        crate::workflow::page::edit(s, &scope(HOME), &edit, platform).unwrap();
    });
    let deleted = delete(&app, HOME);
    change(&app, |s| {
        set_entry(
            s,
            DEFAULT_PROFILE_ID,
            "hold_keys",
            "second",
            key("second", "f16"),
        )
    });
    let restored = undo(&app, &deleted);
    let settings = app.settings();
    let home = settings.profiles.iter().find(|p| p.id == HOME).unwrap();
    assert_eq!(home.values.workflow.as_ref().unwrap()["hold_ms"], 450);
    assert_eq!(restored.moved.len(), 1);
}

/// Beside other values it holds its own, and a value set in it since stays.
#[test]
fn it_follows_again_only_where_the_defaults_are_what_it_held() {
    let app = beside_changed_workflow();
    let deleted = delete(&app, HOME);
    let mut taken = give_the_defaults(&app, "hold_keys", Some("both"));
    taken.held = undo(&app, &deleted).held;
    assert_eq!(taken.held.len(), 1);
    let key = json!({ "id": "both", "name": "", "shortcut": "f16" });
    change(&app, |s| {
        set_entry(s, HOME, "hold_keys", "both", key.clone())
    });
    take_back(&app, &taken);
    let settings = app.settings();
    let home = settings.profiles.iter().find(|p| p.id == HOME).unwrap();
    assert!(home.own_entries["hold_keys"].own.contains("both"));
    let keys = serde_json::to_value(&home.values.hold_keys).unwrap();
    let has = |one: &Value| one["id"] == "both" && one["shortcut"] == "f16";
    assert!(keys.as_array().unwrap().iter().any(has));
}

fn gone_for_good(s: &mut AppSettings, id: &str) {
    crate::prompt_library::delete(s, id, None).unwrap();
}

/// Gives Work a workflow a person changed, and leaves an earlier state of
/// it to bring back.
fn with_changed_workflow(app: &FakeApp) {
    for ms in [450, 650] {
        change(app, |s| {
            crate::workflow::page::edit(
                s,
                &scope(WORK),
                &json!({ "op": "set_hold_ms", "ms": ms }),
                crate::settings::system_platform(),
            )
            .unwrap();
        });
    }
}

#[test]
fn a_changed_workflow_comes_back_with_the_states_kept_of_it() {
    let app = app();
    with_changed_workflow(&app);
    let before = all(&app);
    let kept = before.1.clone().unwrap()["layers"][WORK]["before"].clone();
    assert_eq!(kept.as_array().unwrap().len(), 2, "{kept}");
    let deleted = delete(&app, WORK);
    assert!(app.file.kept().unwrap()["layers"].get(WORK).is_none());
    let deleted = through_the_window(&deleted, &WindowMarks::new());
    // The key stays a mark here: this test's file knows no window.
    undo(&app, &deleted);
    let now = all(&app);
    assert_eq!(now.1, before.1);
    let workflow = |settings: &Value| settings["profiles"][0]["values"]["workflow"].clone();
    assert!(workflow(&before.0).is_object());
    assert_eq!(workflow(&now.0), workflow(&before.0));
}

#[test]
fn a_changed_workflow_stays_what_it_was_beside_other_defaults() {
    let app = app();
    with_changed_workflow(&app);
    let before = work(&app).unwrap();
    let deleted = delete(&app, WORK);
    change(&app, |s| {
        set(s, DEFAULT_PROFILE_ID, "post_process_mode", json!("always"));
        set_entry(
            s,
            DEFAULT_PROFILE_ID,
            "hold_keys",
            "other",
            json!({ "id": "other", "name": "", "shortcut": "f15", "append_text": "" }),
        );
    });
    undo(&app, &deleted);
    let now = work(&app).unwrap();
    assert_eq!(now.values.workflow, before.values.workflow);
    assert_eq!(now.values.hold_keys, before.values.hold_keys);
    assert_eq!(
        now.values.post_process_mode,
        before.values.post_process_mode
    );
}

#[test]
fn deleting_what_isn_t_there_changes_nothing() {
    let app = app();
    let before = all(&app);
    assert!(delete_stored(&app, "gone", &[]).is_err());
    assert!(delete_stored(&app, DEFAULT_PROFILE_ID, &[]).is_err());
    assert_eq!(all(&app), before);
}

/// Every value a profile can hold as its own comes back, whichever is added
/// to them.
#[test]
fn every_value_held_as_its_own_comes_back() {
    let app = app();
    change(&app, |s| {
        for field in profile_layers::field_names() {
            if field != super::super::WORKFLOW_FIELD {
                profile_layers::hold_value(s, WORK, &field).unwrap();
            }
        }
    });
    let held = work(&app).unwrap();
    assert!(held.own.len() + held.own_entries.len() > 40, "{held:?}");
    assert!(LIST_FIELDS
        .iter()
        .any(|l| held.own_entries.contains_key(l.field)));
    let before = all(&app);
    let deleted = delete(&app, WORK);
    undo(&app, &deleted);
    assert_eq!(all(&app), before);
}
