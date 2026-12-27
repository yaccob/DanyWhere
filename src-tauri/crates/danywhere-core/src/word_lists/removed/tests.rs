//! Each test compares the defaults and every profile, as stored, with what
//! they were before the removal.

use super::*;
use crate::profiles::{self, ProfileValues, DEFAULT_PROFILE_ID};
use crate::word_lists::{delete_list, merged_vocabulary, restore_list};

mod never_removed;
mod partly_taken_back;

const NAMES: &str = "word_list_1795300000001";
const WORK: &str = "profile_1795300000001";
const HOME: &str = "profile_1795300000002";

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

fn profile(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

fn names() -> WordsOf {
    WordsOf::List {
        id: NAMES.to_string(),
    }
}

fn every_list() -> [WordsOf; 3] {
    [WordsOf::CustomWords, WordsOf::ProfileWords, names()]
}

/// Each list holds A, B, C and D in the defaults; Work and Home follow them.
fn stored() -> AppSettings {
    let words = strings(&["A", "B", "C", "D"]);
    let values = ProfileValues {
        custom_words: words.clone(),
        profile_words: words.clone(),
        word_lists: vec![WordList {
            id: NAMES.to_string(),
            name: "Names".to_string(),
            words,
        }],
        ..ProfileValues::default()
    };
    let mut settings = AppSettings {
        default_values: Some(values.clone()),
        active_profile_id: DEFAULT_PROFILE_ID.to_string(),
        profiles: [(WORK, "Work"), (HOME, "Home")]
            .map(|(id, name)| Profile::new(id, name, values.clone()))
            .into(),
        ..AppSettings::default()
    };
    profile_layers::propagate(&mut settings);
    settings
}

fn layers(settings: &AppSettings) -> (ProfileValues, Vec<Profile>) {
    (
        profiles::default_values(settings),
        settings.profiles.clone(),
    )
}

fn words(settings: &AppSettings, scope: &Scope, of: &WordsOf) -> Vec<String> {
    list_of(settings, scope, of).unwrap().words
}

fn add(settings: &mut AppSettings, scope: &Scope, of: &WordsOf, word: &str) {
    let mut list = list_of(settings, scope, of).unwrap();
    list.words.push(word.to_string());
    store(settings, scope, of, &list).unwrap();
}

fn remove(settings: &mut AppSettings, scope: &Scope, of: &WordsOf, word: &str) -> RemovedWords {
    remove_word(settings, scope, of, word, None).unwrap()
}

#[test]
fn undo_puts_each_word_back_at_its_place_and_who_followed_follows_again() {
    for of in every_list() {
        for scope in [Scope::Defaults, profile(WORK)] {
            for word in ["A", "B", "C", "D"] {
                let mut s = stored();
                let before = layers(&s);
                let removed = remove(&mut s, &scope, &of, word);
                let left = words(&s, &scope, &of);
                assert_eq!(left.len(), 3, "{of:?} {scope:?}");
                assert!(!left.contains(&word.to_string()));
                restore_words(&mut s, &removed).unwrap();
                assert_eq!(layers(&s), before, "{of:?} {scope:?} {word}");
            }
        }
    }
}

#[test]
fn words_removed_one_after_the_other_come_back_together() {
    for of in every_list() {
        for scope in [Scope::Defaults, profile(WORK)] {
            let mut s = stored();
            let before = layers(&s);
            let mut removed = None;
            for word in ["B", "A", "D", "C"] {
                removed = Some(remove_word(&mut s, &scope, &of, word, removed).unwrap());
            }
            assert!(words(&s, &scope, &of).is_empty());
            restore_words(&mut s, &removed.unwrap()).unwrap();
            assert_eq!(layers(&s), before, "{of:?} {scope:?}");
        }
    }
}

#[test]
fn what_was_added_since_stays_and_a_profile_that_added_keeps_its_own() {
    for of in every_list() {
        let mut s = stored();
        let work = profile(WORK);
        let removed = remove(&mut s, &work, &of, "B");
        add(&mut s, &work, &of, "New");
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(words(&s, &work, &of), ["A", "B", "C", "D", "New"]);
        assert!(!follows(profile_of(&s, WORK).unwrap(), &of));
        assert_eq!(words(&s, &Scope::Defaults, &of), ["A", "B", "C", "D"]);
    }
}

#[test]
fn a_profile_with_a_list_of_its_own_keeps_it_its_own() {
    for of in every_list() {
        let mut s = stored();
        let work = profile(WORK);
        // Its own, and the same as the defaults'.
        let list = list_of(&s, &work, &of).unwrap();
        store(&mut s, &work, &of, &list).unwrap();
        let before = layers(&s);
        let removed = remove(&mut s, &work, &of, "B");
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(layers(&s), before);
        assert!(!follows(profile_of(&s, WORK).unwrap(), &of));
    }
}

#[test]
fn a_profile_that_changed_the_shortened_list_gets_the_defaults_word_back_too() {
    for of in every_list() {
        let mut s = stored();
        let removed = remove(&mut s, &Scope::Defaults, &of, "B");
        add(&mut s, &profile(WORK), &of, "New");
        restore_words(&mut s, &removed).unwrap();
        let work = words(&s, &profile(WORK), &of);
        assert_eq!(work, ["A", "B", "C", "D", "New"]);
        assert_eq!(words(&s, &profile(HOME), &of), ["A", "B", "C", "D"]);
        assert!(follows(profile_of(&s, HOME).unwrap(), &of));
    }
}

#[test]
fn after_change_the_default_instead_the_defaults_get_the_words_back() {
    for of in every_list() {
        let mut s = stored();
        let before = layers(&s);
        let work = profile(WORK);
        let removed = remove(&mut s, &work, &of, "B");
        let removed = remove_word(&mut s, &work, &of, "C", Some(removed)).unwrap();
        let field = match &of {
            WordsOf::CustomWords => CUSTOM,
            WordsOf::ProfileWords => PROFILE,
            WordsOf::List { .. } => LISTS,
        };
        profile_layers::adopt_as_default(&mut s, WORK, field).unwrap();
        assert_eq!(words(&s, &Scope::Defaults, &of), ["A", "D"]);
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(layers(&s), before, "{of:?}");
    }
}

#[test]
fn undo_changes_nothing_where_the_profile_follows_the_defaults_again() {
    for of in every_list() {
        let mut s = stored();
        let before = layers(&s);
        let removed = remove(&mut s, &profile(WORK), &of, "B");
        match &of {
            WordsOf::List { id } => profile_layers::reset_entry(&mut s, WORK, LISTS, id).unwrap(),
            _ => profile_layers::reset_profile(&mut s, WORK).unwrap(),
        }
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(layers(&s), before);
    }
}

#[test]
fn a_word_the_defaults_lost_too_still_comes_back_to_the_profile() {
    for of in every_list() {
        let mut s = stored();
        let work = profile(WORK);
        let removed = remove(&mut s, &work, &of, "B");
        remove(&mut s, &Scope::Defaults, &of, "B");
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(words(&s, &work, &of), ["A", "B", "C", "D"]);
        assert_eq!(words(&s, &Scope::Defaults, &of), ["A", "C", "D"]);
    }
}

#[test]
fn what_else_changed_in_the_defaults_reaches_a_profile_that_gets_such_a_word_back() {
    for of in every_list() {
        let mut s = stored();
        let work = profile(WORK);
        let removed = remove(&mut s, &work, &of, "B");
        for word in ["B", "C"] {
            remove(&mut s, &Scope::Defaults, &of, word);
        }
        add(&mut s, &Scope::Defaults, &of, "New");
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(words(&s, &work, &of), ["A", "B", "D", "New"], "{of:?}");
        assert_eq!(words(&s, &Scope::Defaults, &of), ["A", "D", "New"]);
    }
}

#[test]
fn a_word_added_again_by_hand_goes_back_to_its_place_and_is_there_once() {
    for of in every_list() {
        let mut s = stored();
        let before = layers(&s);
        let removed = remove(&mut s, &profile(WORK), &of, "B");
        add(&mut s, &profile(WORK), &of, "B");
        // Removed once more: it keeps the place it had first.
        let removed = remove_word(&mut s, &profile(WORK), &of, "B", Some(removed)).unwrap();
        assert_eq!(removed.words.len(), 1);
        add(&mut s, &profile(WORK), &of, "B");
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(layers(&s), before);
    }
}

#[test]
fn a_word_a_profile_removed_itself_meanwhile_stays_removed_there() {
    for of in every_list() {
        let mut s = stored();
        let removed = remove(&mut s, &Scope::Defaults, &of, "B");
        add(&mut s, &Scope::Defaults, &of, "B");
        remove(&mut s, &profile(WORK), &of, "B");
        let removed = remove_word(&mut s, &Scope::Defaults, &of, "B", Some(removed)).unwrap();
        restore_words(&mut s, &removed).unwrap();
        for scope in [Scope::Defaults, profile(HOME)] {
            assert_eq!(words(&s, &scope, &of), ["A", "B", "C", "D"], "{scope:?}");
        }
        assert_eq!(words(&s, &profile(WORK), &of), ["A", "C", "D"], "{of:?}");
    }
}

#[test]
fn a_list_renamed_since_keeps_its_name() {
    let mut s = stored();
    let work = profile(WORK);
    let removed = remove(&mut s, &work, &names(), "B");
    let mut list = list_of(&s, &work, &names()).unwrap();
    list.name = "Clients".to_string();
    store(&mut s, &work, &names(), &list).unwrap();
    restore_words(&mut s, &removed).unwrap();
    let list = list_of(&s, &work, &names()).unwrap();
    assert_eq!((list.name.as_str(), list.words.len()), ("Clients", 4));
}

#[test]
fn a_list_deleted_since_takes_its_words_only_once_it_is_back() {
    for scope in [Scope::Defaults, profile(WORK)] {
        let mut s = stored();
        let before = layers(&s);
        let removed = remove(&mut s, &scope, &names(), "B");
        let deleted = delete_list(&mut s, &scope, NAMES, &[]).unwrap();
        let without = layers(&s);
        assert!(restore_words(&mut s, &removed).is_err());
        assert_eq!(layers(&s), without);
        restore_list(&mut s, &deleted).unwrap();
        restore_words(&mut s, &removed).unwrap();
        assert_eq!(layers(&s), before, "{scope:?}");
    }
}

#[test]
fn a_list_the_defaults_deleted_since_stays_the_profiles_own() {
    let mut s = stored();
    let removed = remove(&mut s, &profile(WORK), &names(), "B");
    delete_list(&mut s, &Scope::Defaults, NAMES, &[]).unwrap();
    restore_words(&mut s, &removed).unwrap();
    assert_eq!(words(&s, &profile(WORK), &names()), ["A", "B", "C", "D"]);
}

#[test]
fn nothing_changes_where_the_word_or_the_profile_is_gone() {
    let mut s = stored();
    let before = layers(&s);
    let of = WordsOf::CustomWords;
    assert!(remove_word(&mut s, &Scope::Defaults, &of, "E", None).is_err());
    assert!(remove_word(&mut s, &profile("gone"), &of, "A", None).is_err());
    let nowhere = WordsOf::List { id: "gone".into() };
    assert!(remove_word(&mut s, &Scope::Defaults, &nowhere, "A", None).is_err());
    assert_eq!(layers(&s), before);

    let removed = remove(&mut s, &profile(WORK), &of, "A");
    profiles::delete(&mut s, WORK, false).unwrap();
    let before = layers(&s);
    assert!(restore_words(&mut s, &removed).is_err());
    assert_eq!(layers(&s), before);
}

#[test]
fn what_was_removed_from_another_list_is_not_added_to() {
    let mut s = stored();
    let other = remove(&mut s, &Scope::Defaults, &WordsOf::ProfileWords, "A");
    let of = WordsOf::CustomWords;
    let removed = remove_word(&mut s, &Scope::Defaults, &of, "B", Some(other)).unwrap();
    assert_eq!(removed.of, of);
    assert_eq!(removed.words.len(), 1);
}

#[test]
fn a_removed_word_goes_to_no_model_until_it_is_back() {
    let mut s = stored();
    s.active_profile_id = WORK.to_string();
    for of in [WordsOf::CustomWords, WordsOf::ProfileWords] {
        remove(&mut s, &profile(WORK), &of, "B");
    }
    profile_layers::propagate(&mut s);
    assert_eq!(merged_vocabulary(&s), ["A", "C", "D"]);
    let removed = remove(&mut s, &profile(WORK), &WordsOf::CustomWords, "C");
    restore_words(&mut s, &removed).unwrap();
    assert!(!merged_vocabulary(&s).contains(&"B".to_string()));
}
