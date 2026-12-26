//! DanyWhere: removing single words from a word list and taking that back
//! ("Undo", for the ten seconds the window offers it). Removing stores at
//! once, so a word stays removed when DanyWhere quits meanwhile; what "Undo"
//! needs goes to the window as [`RemovedWords`] and comes back with it.
//! Words removed one soon after the other from the same list share one
//! "Undo", so each further one is added to what the window already holds.
//!
//! "Undo" puts back the words, each at its place, never the whole list from
//! before: a word added, another list changed or another profile switched to
//! meanwhile stays as it is. A profile that followed the defaults in the
//! list until the removal follows them again, unless it changed the list in
//! another way too.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::deleted::{holds_own, profile_of, values_of, LISTS};
use super::WordList;
use crate::back_in_place::{place, with_earlier};
use crate::profile_layers::{self, Scope};
use crate::profiles::Profile;
use crate::settings::AppSettings;

const CUSTOM: &str = "custom_words";
const PROFILE: &str = "profile_words";

/// Which of a scope's lists words were removed from.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WordsOf {
    /// The word list every dictation gets.
    CustomWords,
    /// The words a profile adds.
    ProfileWords,
    /// The named list with this id.
    List { id: String },
}

/// Words removed from one list, with what "Undo" needs to put them back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct RemovedWords {
    /// Where they were removed: in the defaults or in a profile.
    pub scope: Scope,
    pub of: WordsOf,
    /// The last one removed comes last.
    pub words: Vec<RemovedWord>,
    /// Removed in a profile that followed the defaults in this list: the
    /// list as it was then.
    pub followed: Option<FollowedWords>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct RemovedWord {
    pub word: String,
    /// The words there before, in their order, with those removed before it
    /// that may still come back.
    pub order: Vec<String>,
    /// Removed in the defaults: the profiles that followed them in this list
    /// and so lost the word too.
    pub followers: Vec<String>,
}

/// A list a profile followed the defaults in.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct FollowedWords {
    /// Empty for a list without a name.
    pub name: String,
    pub words: Vec<String>,
}

/// The list `of` names in `scope`; one without a name has an empty one.
fn list_of(settings: &AppSettings, scope: &Scope, of: &WordsOf) -> Result<WordList, String> {
    let values = values_of(settings, scope)?;
    let plain = |words| WordList {
        id: String::new(),
        name: String::new(),
        words,
    };
    match of {
        WordsOf::CustomWords => Ok(plain(values.custom_words)),
        WordsOf::ProfileWords => Ok(plain(values.profile_words)),
        WordsOf::List { id } => values
            .word_lists
            .into_iter()
            .find(|list| &list.id == id)
            .ok_or_else(|| format!("Word list '{id}' not found")),
    }
}

/// Stores `list` as the one `of` names in `scope`; in a profile it becomes
/// the profile's own.
fn store(
    settings: &mut AppSettings,
    scope: &Scope,
    of: &WordsOf,
    list: &WordList,
) -> Result<(), String> {
    let json = |value: serde_json::Result<Value>| value.map_err(|e| e.to_string());
    let words = || json(serde_json::to_value(&list.words));
    match of {
        WordsOf::CustomWords => profile_layers::set_value(settings, scope, CUSTOM, words()?),
        WordsOf::ProfileWords => profile_layers::set_value(settings, scope, PROFILE, words()?),
        WordsOf::List { id } => {
            let entry = json(serde_json::to_value(list))?;
            profile_layers::set_entry(settings, scope, LISTS, id, entry)
        }
    }
}

/// Whether `profile` follows the defaults in the list.
fn follows(profile: &Profile, of: &WordsOf) -> bool {
    match of {
        WordsOf::CustomWords => !profile.own.contains(CUSTOM),
        WordsOf::ProfileWords => !profile.own.contains(PROFILE),
        WordsOf::List { id } => !holds_own(profile, id),
    }
}

/// Removes `word` from a list. `earlier`: what was removed from the same
/// list before and can still be taken back; the answer holds both. A word
/// removed once more since keeps the place it had the first time, but only
/// the profiles that follow the defaults now lose it with them.
pub fn remove_word(
    settings: &mut AppSettings,
    scope: &Scope,
    of: &WordsOf,
    word: &str,
    earlier: Option<RemovedWords>,
) -> Result<RemovedWords, String> {
    let mut list = list_of(settings, scope, of)?;
    if !list.words.iter().any(|one| one == word) {
        return Err("The word isn't on the list".to_string());
    }
    let mut removed = earlier
        .filter(|earlier| &earlier.scope == scope && &earlier.of == of)
        .unwrap_or_else(|| RemovedWords {
            scope: scope.clone(),
            of: of.clone(),
            words: Vec::new(),
            followed: None,
        });
    let followers = match scope {
        Scope::Defaults => {
            let following = settings.profiles.iter().filter(|p| follows(p, of));
            following.map(|p| p.id.clone()).collect()
        }
        Scope::Profile { id } => {
            if follows(profile_of(settings, id)?, of) {
                removed.followed = Some(FollowedWords {
                    name: list.name.clone(),
                    words: list.words.clone(),
                });
            }
            Vec::new()
        }
    };
    if let Some(again) = removed.words.iter_mut().find(|one| one.word == word) {
        again.followers = followers;
    } else {
        let before = removed.words.last();
        let before = before.map(|one| one.order.as_slice()).unwrap_or_default();
        removed.words.push(RemovedWord {
            word: word.to_string(),
            order: with_earlier(list.words.clone(), before, String::as_str),
            followers,
        });
    }
    list.words.retain(|one| one != word);
    store(settings, scope, of, &list)?;
    Ok(removed)
}

/// Puts `removed` among `words` at its place. `also`: a list in the same
/// order, for words that came to `words` since.
fn put_back(words: &mut Vec<String>, removed: &RemovedWord, also: &[String]) {
    words.retain(|word| word != &removed.word);
    let there: Vec<&str> = words.iter().map(String::as_str).collect();
    let order = with_earlier(removed.order.clone(), also, String::as_str);
    let order: Vec<&str> = order.iter().map(String::as_str).collect();
    let at = place(&there, &order, &removed.word);
    words.insert(at, removed.word.clone());
}

/// Takes the removals of `removed` back. Fails, and changes nothing, where
/// the profile or the list is gone.
pub fn restore_words(settings: &mut AppSettings, removed: &RemovedWords) -> Result<(), String> {
    let mut next = settings.clone();
    let of = &removed.of;
    let mut scope = &removed.scope;
    let mut list = list_of(&next, scope, of)?;
    let gone: Vec<&RemovedWord> = removed
        .words
        .iter()
        .rev()
        .filter(|one| !list.words.contains(&one.word))
        .collect();
    if let Scope::Profile { id } = scope {
        if follows(profile_of(&next, id)?, of) {
            // It follows the defaults again since, and has the words of them.
            if gone.is_empty() {
                return Ok(());
            }
            // The defaults took over the list without the words ("Change the
            // Default Instead"): there they are missing now.
            if removed.followed.is_some() {
                scope = &Scope::Defaults;
                list = list_of(&next, scope, of)?;
            }
        }
    }
    // The defaults may have got words back meanwhile, and a profile with
    // them (`give_followers`).
    let also = match (scope, list_of(&next, &Scope::Defaults, of)) {
        (Scope::Profile { .. }, Ok(defaults)) => defaults.words,
        _ => Vec::new(),
    };
    for one in removed.words.iter().rev() {
        put_back(&mut list.words, one, &also);
    }
    store(&mut next, scope, of, &list)?;
    match scope {
        Scope::Defaults => give_followers(&mut next, of, &gone)?,
        Scope::Profile { id } => follow_again(&mut next, id, removed, &list)?,
    }
    *settings = next;
    Ok(())
}

/// Gives the words that came back to the defaults also to the profiles that
/// lost them by following, and changed the list for themselves since.
fn give_followers(
    settings: &mut AppSettings,
    of: &WordsOf,
    back: &[&RemovedWord],
) -> Result<(), String> {
    for one in back {
        for id in &one.followers {
            // Deleted since, or following still.
            if !profile_of(settings, id).is_ok_and(|profile| !follows(profile, of)) {
                continue;
            }
            let scope = Scope::Profile { id: id.clone() };
            // It may have deleted the list for itself.
            let Ok(mut list) = list_of(settings, &scope, of) else {
                continue;
            };
            if !list.words.contains(&one.word) {
                put_back(&mut list.words, one, &[]);
                store(settings, &scope, of, &list)?;
            }
        }
    }
    Ok(())
}

/// Couples the list of profile `id` to the defaults again where it followed
/// them until the removal, and `list`, what it holds now, is what it had
/// then, but for words the defaults have, or what the defaults have. Where
/// the defaults lack a word that came back here, the profile keeps a list of
/// its own: the defaults' of now with that word.
fn follow_again(
    settings: &mut AppSettings,
    id: &str,
    removed: &RemovedWords,
    list: &WordList,
) -> Result<(), String> {
    let Some(before) = &removed.followed else {
        return Ok(());
    };
    // A list the defaults deleted since stays the profile's own.
    let Ok(default) = list_of(settings, &Scope::Defaults, &removed.of) else {
        return Ok(());
    };
    // Following defaults that lost a word too would take it away again.
    let has = |one: &RemovedWord| default.words.contains(&one.word);
    let all_in = |words: &[String], among: &[&[String]]| {
        let mut words = words.iter();
        words.all(|word| among.iter().any(|list| list.contains(word)))
    };
    // Nobody can move a word in a list, so another order is no change of the
    // person's.
    let unchanged = (list.name == before.name
        && all_in(&before.words, &[&list.words])
        && all_in(&list.words, &[&before.words, &default.words]))
        || (list.name == default.name
            && all_in(&default.words, &[&list.words])
            && all_in(&list.words, &[&default.words]));
    if !unchanged {
        return Ok(());
    }
    if !removed.words.iter().all(has) {
        let mut now = default;
        for one in removed.words.iter().rev() {
            put_back(&mut now.words, one, &list.words);
        }
        let scope = Scope::Profile { id: id.to_string() };
        return store(settings, &scope, &removed.of, &now);
    }
    match &removed.of {
        WordsOf::CustomWords => profile_layers::reset_values(settings, id, &[CUSTOM.to_string()]),
        WordsOf::ProfileWords => profile_layers::reset_values(settings, id, &[PROFILE.to_string()]),
        WordsOf::List { id: list } => profile_layers::reset_entry(settings, id, LISTS, list),
    }
}

#[cfg(test)]
mod tests;
