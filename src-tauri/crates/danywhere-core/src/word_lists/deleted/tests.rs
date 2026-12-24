//! Each test compares the defaults and every profile, as stored, with what
//! they were before the deleting.

use super::*;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::word_lists::active_list;

mod never_deleted;

const NAMES: &str = "word_list_1795300000001";
const CODE: &str = "word_list_1795300000002";
const PLACES: &str = "word_list_1795300000003";
const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";
const PLAY: &str = "profile_1795300000003";

fn list(id: &str, name: &str, words: &[&str]) -> WordList {
    WordList {
        id: id.to_string(),
        name: name.to_string(),
        words: words.iter().map(|w| w.to_string()).collect(),
    }
}

fn profile(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

/// The defaults with three lists, "Names" active, and three profiles: Work
/// follows them in everything, Home chose "Names" itself, Play switched it
/// off.
fn stored() -> AppSettings {
    let values = ProfileValues {
        word_lists: vec![
            list(NAMES, "Names", &["Sayuri", "Jakob", "Ana"]),
            list(CODE, "Code", &["Rust", "Tauri"]),
            list(PLACES, "Places", &["Graz"]),
        ],
        active_word_list_id: Some(NAMES.to_string()),
        ..ProfileValues::default()
    };
    let mut settings = AppSettings {
        default_values: Some(values.clone()),
        active_profile_id: DEFAULT_PROFILE_ID.to_string(),
        profiles: [(WORK, "Work"), (HOME, "Home"), (PLAY, "Play")]
            .map(|(id, name)| Profile::new(id, name, values.clone()))
            .into(),
        ..AppSettings::default()
    };
    profile_layers::propagate(&mut settings);
    choose(&mut settings, &profile(HOME), Some(NAMES));
    profile_layers::remove_entry(&mut settings, &profile(PLAY), LISTS, NAMES).unwrap();
    settings
}

fn choose(settings: &mut AppSettings, scope: &Scope, id: Option<&str>) {
    let id = id.map_or(Value::Null, Value::from);
    profile_layers::set_value(settings, scope, ACTIVE, id).unwrap();
}

fn set_list(settings: &mut AppSettings, scope: &Scope, list: WordList) {
    let id = list.id.clone();
    let entry = serde_json::to_value(list).unwrap();
    profile_layers::set_entry(settings, scope, LISTS, &id, entry).unwrap();
}

/// What the layers hold: the defaults' values and every profile.
fn layers(settings: &AppSettings) -> (ProfileValues, Vec<Profile>) {
    (
        profiles::default_values(settings),
        settings.profiles.clone(),
    )
}

fn ids(settings: &AppSettings, scope: &Scope) -> Vec<String> {
    let values = values_of(settings, scope).unwrap();
    values.word_lists.into_iter().map(|list| list.id).collect()
}

fn active(settings: &AppSettings, scope: &Scope) -> Option<String> {
    values_of(settings, scope).unwrap().active_word_list_id
}

#[test]
fn deleting_in_the_defaults_deletes_it_for_whoever_follows_them() {
    let mut s = stored();
    let deleted = delete_list(&mut s, &Scope::Defaults, NAMES, &[]).unwrap();
    assert_eq!(deleted.list.words, ["Sayuri", "Jakob", "Ana"]);
    for scope in [Scope::Defaults, profile(WORK), profile(HOME), profile(PLAY)] {
        assert_eq!(ids(&s, &scope), [CODE, PLACES], "{scope:?}");
    }
    assert_eq!(active(&s, &Scope::Defaults), None);
    assert_eq!(active(&s, &profile(WORK)), None);
    assert!(active_list(&s).is_none());
}

#[test]
fn undo_gives_back_the_words_the_place_and_every_profiles_use() {
    for id in [NAMES, CODE, PLACES] {
        let mut s = stored();
        choose(&mut s, &Scope::Defaults, Some(id));
        let before = layers(&s);
        let deleted = delete_list(&mut s, &Scope::Defaults, id, &[]).unwrap();
        assert_ne!(layers(&s), before);
        restore_list(&mut s, &deleted).unwrap();
        assert_eq!(layers(&s), before, "{id}");
        assert_eq!(active_list(&s).map(|list| list.id.as_str()), Some(id));
    }
}

#[test]
fn undo_leaves_a_list_that_was_not_active_switched_off() {
    let mut s = stored();
    let before = layers(&s);
    let deleted = delete_list(&mut s, &Scope::Defaults, CODE, &[]).unwrap();
    assert_eq!(active(&s, &Scope::Defaults).as_deref(), Some(NAMES));
    restore_list(&mut s, &deleted).unwrap();
    assert_eq!(layers(&s), before);
}

#[test]
fn undo_in_a_profile_gives_it_back_as_it_held_it() {
    // Followed; another version of the defaults'; one only it has; each
    // active by the defaults' choice, by its own, or not.
    type Before = fn(&mut AppSettings);
    let cases: [(&str, &str, &str, Before); 5] = [
        ("followed", WORK, NAMES, |_| {}),
        ("followed, chosen itself", HOME, NAMES, |_| {}),
        ("not active", WORK, CODE, |_| {}),
        ("its own version", WORK, NAMES, |s| {
            set_list(s, &profile(WORK), list(NAMES, "Clients", &["Zoe", "Al"]))
        }),
        ("only there", WORK, "word_list_9", |s| {
            set_list(s, &profile(WORK), list("word_list_8", "One", &["1"]));
            set_list(s, &profile(WORK), list("word_list_9", "Two", &["2", "1"]));
            set_list(s, &profile(WORK), list("word_list_10", "Three", &[]));
            choose(s, &profile(WORK), Some("word_list_9"));
        }),
    ];
    for (name, at, id, change) in cases {
        let mut s = stored();
        change(&mut s);
        let before = layers(&s);
        let deleted = delete_list(&mut s, &profile(at), id, &[]).unwrap();
        assert!(!ids(&s, &profile(at)).contains(&id.to_string()), "{name}");
        assert_eq!(ids(&s, &Scope::Defaults), [NAMES, CODE, PLACES], "{name}");
        restore_list(&mut s, &deleted).unwrap();
        assert_eq!(layers(&s), before, "{name}");
    }
}

#[test]
fn undo_keeps_what_was_changed_meanwhile() {
    let mut s = stored();
    let deleted = delete_list(&mut s, &Scope::Defaults, NAMES, &[]).unwrap();
    set_list(
        &mut s,
        &Scope::Defaults,
        list(CODE, "Programs", &["Rust", "Zig"]),
    );
    set_list(
        &mut s,
        &Scope::Defaults,
        list("word_list_9", "New", &["one"]),
    );
    choose(&mut s, &Scope::Defaults, Some(CODE));
    s.active_profile_id = WORK.to_string();
    restore_list(&mut s, &deleted).unwrap();
    assert_eq!(
        ids(&s, &Scope::Defaults),
        [NAMES, CODE, PLACES, "word_list_9"]
    );
    assert_eq!(s.word_lists[1], list(CODE, "Programs", &["Rust", "Zig"]));
    assert_eq!(active(&s, &Scope::Defaults).as_deref(), Some(CODE));
    // Home chose "Names" itself and still does.
    assert_eq!(active(&s, &profile(HOME)).as_deref(), Some(NAMES));
    assert_eq!(s.active_profile_id, WORK);
}

#[test]
fn a_list_made_meanwhile_stays_behind_the_one_that_comes_back() {
    let new = |s: &mut AppSettings| set_list(s, &Scope::Defaults, list("word_list_9", "New", &[]));
    // The only list there is deleted, and another one made.
    let mut s = stored();
    for id in [CODE, PLACES] {
        delete_list(&mut s, &Scope::Defaults, id, &[]).unwrap();
    }
    let deleted = delete_list(&mut s, &Scope::Defaults, NAMES, &[]).unwrap();
    new(&mut s);
    restore_list(&mut s, &deleted).unwrap();
    assert_eq!(ids(&s, &Scope::Defaults), [NAMES, "word_list_9"]);
    // The lists around it are gone too by then.
    let mut s = stored();
    let deleted = delete_list(&mut s, &Scope::Defaults, CODE, &[]).unwrap();
    new(&mut s);
    for id in [NAMES, PLACES] {
        delete_list(&mut s, &Scope::Defaults, id, &deleted.order).unwrap();
    }
    restore_list(&mut s, &deleted).unwrap();
    assert_eq!(ids(&s, &Scope::Defaults), [CODE, "word_list_9"]);
}

#[test]
fn a_profiles_own_lists_keep_their_order_beside_a_new_one_of_the_defaults() {
    let mut s = stored();
    let work = profile(WORK);
    set_list(&mut s, &work, list("word_list_7", "One", &[]));
    let deleted = delete_list(&mut s, &work, PLACES, &[]).unwrap();
    set_list(&mut s, &work, list("word_list_8", "Two", &[]));
    set_list(&mut s, &Scope::Defaults, list("word_list_9", "New", &[]));
    let there = ids(&s, &work);
    let own = delete_list(&mut s, &work, "word_list_8", &deleted.order).unwrap();
    restore_list(&mut s, &own).unwrap();
    assert_eq!(ids(&s, &work), there);
}

#[test]
fn two_deleted_lists_come_back_in_either_order() {
    for first_deleted in [[NAMES, CODE], [CODE, NAMES], [PLACES, CODE]] {
        for first_undone in [0, 1] {
            let mut s = stored();
            let before = layers(&s);
            let mut order = Vec::new();
            let deleted = first_deleted.map(|id| {
                let deleted = delete_list(&mut s, &Scope::Defaults, id, &order).unwrap();
                order = deleted.order.clone();
                deleted
            });
            restore_list(&mut s, &deleted[first_undone]).unwrap();
            restore_list(&mut s, &deleted[1 - first_undone]).unwrap();
            assert_eq!(
                layers(&s),
                before,
                "{first_deleted:?}, {first_undone} first"
            );
        }
    }
}

#[test]
fn a_list_deleted_in_a_profile_and_then_in_the_defaults_comes_back_in_both() {
    for first_undone in [0, 1] {
        let mut s = stored();
        let before = layers(&s);
        let deleted = [profile(WORK), Scope::Defaults]
            .map(|at| delete_list(&mut s, &at, NAMES, &[]).unwrap());
        restore_list(&mut s, &deleted[first_undone]).unwrap();
        restore_list(&mut s, &deleted[1 - first_undone]).unwrap();
        assert_eq!(layers(&s), before, "{first_undone} first");
    }
}

#[test]
fn undo_of_the_defaults_leaves_it_deleted_in_the_profile_it_was_deleted_in() {
    let mut s = stored();
    delete_list(&mut s, &profile(WORK), NAMES, &[]).unwrap();
    let before = layers(&s);
    let deleted = delete_list(&mut s, &Scope::Defaults, NAMES, &[]).unwrap();
    restore_list(&mut s, &deleted).unwrap();
    assert_eq!(layers(&s), before);
    assert_eq!(ids(&s, &profile(WORK)), [CODE, PLACES]);
}

#[test]
fn undo_twice_changes_nothing_more() {
    let mut s = stored();
    for scope in [Scope::Defaults, profile(WORK)] {
        let deleted = delete_list(&mut s, &scope, NAMES, &[]).unwrap();
        restore_list(&mut s, &deleted).unwrap();
        let once = layers(&s);
        restore_list(&mut s, &deleted).unwrap();
        assert_eq!(layers(&s), once);
    }
}

#[test]
fn without_its_profile_nothing_is_undone_and_nothing_changes() {
    let mut s = stored();
    let in_work = delete_list(&mut s, &profile(WORK), NAMES, &[]).unwrap();
    let in_defaults = delete_list(&mut s, &Scope::Defaults, NAMES, &[]).unwrap();
    profiles::delete(&mut s, WORK, false).unwrap();
    profiles::delete(&mut s, PLAY, false).unwrap();
    let before = layers(&s);
    assert!(restore_list(&mut s, &in_work).is_err());
    assert_eq!(layers(&s), before);
    // One that had switched it off is no reason not to.
    restore_list(&mut s, &in_defaults).unwrap();
    assert_eq!(ids(&s, &profile(HOME)), [NAMES, CODE, PLACES]);
}

#[test]
fn a_list_that_is_not_there_is_not_deleted() {
    let mut s = stored();
    let before = layers(&s);
    assert!(delete_list(&mut s, &Scope::Defaults, "gone", &[]).is_err());
    assert!(delete_list(&mut s, &profile("gone"), NAMES, &[]).is_err());
    assert!(delete_list(&mut s, &profile(PLAY), NAMES, &[]).is_err());
    assert_eq!(layers(&s), before);
}
