//! Deleting a speech model, which may be the one selected: the loaded model
//! is unloaded first, and the selection is emptied so that no dictation
//! loads the model again while its files go.
//!
//! DanyWhere (review of 2026-12-05, no. 33): the selection is emptied
//! under the settings' lock only while it still names the model, so a model
//! chosen while the deleted one unloads stays selected; and it is given back
//! when the delete fails, since the model is still there.
//!
//! Before a delete, [`speech_model_users`] says who dictates with the model,
//! so that the question can name them.

use serde::Serialize;
use specta::Type;

use crate::profiles::{self, DEFAULT_PROFILE_ID};
use crate::settings::{self, AppSettings, SettingsFile};

/// Who dictates with a speech model: the defaults, and every profile that
/// holds it as its own speech model. A profile that follows the defaults'
/// speech model isn't named: the defaults stand for it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Default, Type)]
pub struct ModelUsers {
    /// The defaults' speech model is this one.
    pub defaults: bool,
    /// The shown names of the profiles with it as their own speech model,
    /// in the order of the profiles, also where it equals the defaults'.
    pub profiles: Vec<String>,
}

/// Who dictates with speech model `model_id` (see [`ModelUsers`]); the
/// values of what is in use are its flat fields, its latest.
pub fn speech_model_users(settings: &AppSettings, model_id: &str) -> ModelUsers {
    if model_id.is_empty() {
        return ModelUsers::default();
    }
    let dictates_with = |id: &str| {
        profiles::values_of(settings, id).is_some_and(|values| values.selected_model == model_id)
    };
    let default_name = profiles::default_profile_name(settings);
    ModelUsers {
        defaults: dictates_with(DEFAULT_PROFILE_ID),
        profiles: settings
            .profiles
            .iter()
            .filter(|profile| profile.own.contains(SELECTED_MODEL) && dictates_with(&profile.id))
            .map(|profile| profiles::display_name(profile, &default_name))
            .collect(),
    }
}

/// The serde name of the speech model's field in `ProfileValues`.
const SELECTED_MODEL: &str = "selected_model";

/// What deleting a speech model needs from the transcription side.
pub trait ModelRemoval {
    /// Fails while the model can't change (a file is transcribing).
    fn ensure_unlocked(&self) -> Result<(), String>;
    /// Unloads the loaded model; waits for the worker, behind any
    /// transcription in progress.
    fn unload(&self) -> Result<(), String>;
    /// Deletes the model's files.
    fn delete(&self, model_id: &str) -> Result<(), String>;
}

/// Deletes the model `model_id`. When it is the selected one, it is
/// unloaded and the selection emptied first, if it still names the model;
/// when the delete then fails, the model is selected again, unless another
/// one was chosen meanwhile.
pub fn delete_model(
    file: &dyn SettingsFile,
    removal: &dyn ModelRemoval,
    model_id: &str,
) -> Result<(), String> {
    if settings::load(file).selected_model != model_id {
        return removal.delete(model_id);
    }
    removal.ensure_unlocked()?;
    removal.unload()?;
    let (before, _) = settings::update(file, |settings| {
        if settings.selected_model == model_id {
            settings.selected_model = String::new();
        }
        Ok(())
    })?;
    let emptied = before.selected_model == model_id;
    let deleted = removal.delete(model_id);
    if deleted.is_err() && emptied {
        let _ = settings::update(file, |settings| {
            if settings.selected_model.is_empty() {
                settings.selected_model = model_id.to_string();
            }
            Ok(())
        });
    }
    deleted
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::settings::testing::MemoryFile;

    const DELETED: &str = "parakeet-tdt-0.6b-v3";
    const OTHER: &str = "whisper-large-v3-turbo";

    /// Another writer's change of the stored settings.
    type Change = Box<dyn FnOnce(&mut settings::AppSettings) + Send>;

    /// The transcription side, recorded; `while_unloading` changes the
    /// stored settings while the model unloads (another writer, e.g. the
    /// user choosing another model), `delete_fails` makes the delete fail.
    #[derive(Default)]
    struct FakeRemoval<'a> {
        calls: Mutex<Vec<String>>,
        file: Option<&'a MemoryFile>,
        while_unloading: Mutex<Option<Change>>,
        delete_fails: bool,
    }

    impl ModelRemoval for FakeRemoval<'_> {
        fn ensure_unlocked(&self) -> Result<(), String> {
            self.calls.lock().unwrap().push("ensure unlocked".into());
            Ok(())
        }

        fn unload(&self) -> Result<(), String> {
            self.calls.lock().unwrap().push("unload".into());
            if let (Some(file), Some(change)) =
                (self.file, self.while_unloading.lock().unwrap().take())
            {
                settings::update(file, |settings| {
                    change(settings);
                    Ok(())
                })?;
            }
            Ok(())
        }

        fn delete(&self, model_id: &str) -> Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("delete {model_id}"));
            if self.delete_fails {
                return Err("Permission denied (os error 13)".into());
            }
            Ok(())
        }
    }

    /// A settings file with `selected` as the selected model.
    fn file_selecting(selected: &str) -> MemoryFile {
        let file = MemoryFile::default();
        settings::update(&file, |settings| {
            settings.selected_model = selected.to_string();
            Ok(())
        })
        .expect("stored");
        file
    }

    fn selected(file: &MemoryFile) -> String {
        settings::load(file).selected_model
    }

    #[test]
    fn deleting_the_selected_model_unloads_it_and_empties_the_selection() {
        let file = file_selecting(DELETED);
        let removal = FakeRemoval::default();
        delete_model(&file, &removal, DELETED).expect("deleted");
        assert_eq!(
            *removal.calls.lock().unwrap(),
            ["ensure unlocked", "unload", &format!("delete {DELETED}")]
        );
        assert_eq!(selected(&file), "");
    }

    #[test]
    fn deleting_another_model_leaves_the_selection_and_the_loaded_model() {
        let file = file_selecting(OTHER);
        let removal = FakeRemoval::default();
        delete_model(&file, &removal, DELETED).expect("deleted");
        assert_eq!(
            *removal.calls.lock().unwrap(),
            [format!("delete {DELETED}")]
        );
        assert_eq!(selected(&file), OTHER);
    }

    /// Review of 2026-12-05, no. 33: a model chosen while the deleted one
    /// unloads stays selected.
    #[test]
    fn a_model_chosen_while_the_deleted_one_unloads_stays_selected() {
        let file = file_selecting(DELETED);
        let removal = FakeRemoval {
            file: Some(&file),
            while_unloading: Mutex::new(Some(Box::new(|settings| {
                settings.selected_model = OTHER.to_string()
            }))),
            ..FakeRemoval::default()
        };
        delete_model(&file, &removal, DELETED).expect("deleted");
        assert_eq!(selected(&file), OTHER, "the new choice is gone");
    }

    /// Review of 2026-12-05, no. 33: when the delete fails, the model is
    /// still there and stays selected.
    #[test]
    fn a_failed_delete_leaves_the_model_selected() {
        let file = file_selecting(DELETED);
        let removal = FakeRemoval {
            delete_fails: true,
            ..FakeRemoval::default()
        };
        let result = delete_model(&file, &removal, DELETED);
        assert_eq!(result, Err("Permission denied (os error 13)".to_string()));
        assert_eq!(selected(&file), DELETED, "no model is selected");
    }

    // ---- Who dictates with a model ------------------------------------------

    use crate::profiles::{ensure_profiles, profile_for_test, Profile};

    /// Settings whose defaults dictate with `defaults`, with the defaults in
    /// use and no profile.
    fn defaults_with(defaults: &str) -> AppSettings {
        let mut s = AppSettings {
            selected_model: defaults.to_string(),
            ..Default::default()
        };
        ensure_profiles(&mut s);
        s
    }

    /// Profile `id` named `name`, with `model` as its own speech model, or
    /// following the defaults' with `None`.
    fn profile(s: &AppSettings, id: &str, name: &str, model: Option<&str>) -> Profile {
        let mut profile = profile_for_test(s, id, name, |values| {
            if let Some(model) = model {
                values.selected_model = model.to_string();
            }
        });
        if model.is_some() {
            profile.own.insert(SELECTED_MODEL.to_string());
        }
        profile
    }

    fn users(defaults: bool, profiles: &[&str]) -> ModelUsers {
        ModelUsers {
            defaults,
            profiles: profiles.iter().map(|name| name.to_string()).collect(),
        }
    }

    #[test]
    fn a_model_nobody_dictates_with_has_no_users() {
        let mut s = defaults_with(OTHER);
        s.profiles.push(profile(&s, "profile_1", "Work", None));
        s.profiles
            .push(profile(&s, "profile_2", "Home", Some("canary-1b-v2")));
        assert_eq!(speech_model_users(&s, DELETED), users(false, &[]));
    }

    #[test]
    fn the_defaults_model_names_the_defaults_and_not_the_profiles_following_them() {
        let mut s = defaults_with(DELETED);
        s.profiles.push(profile(&s, "profile_1", "Work", None));
        s.profiles.push(profile(&s, "profile_2", "Home", None));
        assert_eq!(speech_model_users(&s, DELETED), users(true, &[]));
    }

    #[test]
    fn a_profiles_own_model_names_that_profile() {
        let mut s = defaults_with(OTHER);
        s.profiles
            .push(profile(&s, "profile_1", "Work", Some(DELETED)));
        s.profiles.push(profile(&s, "profile_2", "Home", None));
        assert_eq!(speech_model_users(&s, DELETED), users(false, &["Work"]));
        assert_eq!(speech_model_users(&s, OTHER), users(true, &[]));
    }

    #[test]
    fn two_profiles_and_the_defaults_are_named_in_the_profiles_order() {
        let mut s = defaults_with(DELETED);
        s.profiles
            .push(profile(&s, "profile_1", "Work", Some(DELETED)));
        s.profiles.push(profile(&s, "profile_2", "Home", None));
        s.profiles
            .push(profile(&s, "profile_3", "Notes", Some(OTHER)));
        s.profiles
            .push(profile(&s, "profile_4", "Mail", Some(DELETED)));
        assert_eq!(
            speech_model_users(&s, DELETED),
            users(true, &["Work", "Mail"])
        );
    }

    /// A profile that holds the defaults' model as its own keeps it when
    /// the defaults' changes, so it is named beside the defaults.
    #[test]
    fn a_profile_whose_own_model_equals_the_defaults_is_named_too() {
        let mut s = defaults_with(DELETED);
        s.profiles
            .push(profile(&s, "profile_1", "Work", Some(DELETED)));
        s.profiles.push(profile(&s, "profile_2", "Home", None));
        assert_eq!(speech_model_users(&s, DELETED), users(true, &["Work"]));
    }

    /// What is in use has its latest values in the flat fields.
    #[test]
    fn the_profile_in_use_counts_with_its_latest_model() {
        let mut s = defaults_with(OTHER);
        s.profiles
            .push(profile(&s, "profile_1", "Work", Some(OTHER)));
        s.active_profile_id = "profile_1".to_string();
        s.selected_model = DELETED.to_string();
        assert_eq!(speech_model_users(&s, DELETED), users(false, &["Work"]));
        assert_eq!(speech_model_users(&s, OTHER), users(true, &[]));
    }

    /// With the defaults in use, their latest model is the flat one.
    #[test]
    fn the_defaults_in_use_count_with_their_latest_model() {
        let mut s = defaults_with(OTHER);
        s.selected_model = DELETED.to_string();
        assert_eq!(speech_model_users(&s, DELETED), users(true, &[]));
        assert_eq!(speech_model_users(&s, OTHER), users(false, &[]));
    }

    /// A profile from before the defaults has no name of its own and is
    /// shown under the defaults' name, as everywhere else.
    #[test]
    fn a_profile_without_a_name_is_named_as_elsewhere() {
        let mut s = defaults_with(OTHER);
        s.profiles.push(profile(&s, "profile_1", "", Some(DELETED)));
        assert_eq!(
            speech_model_users(&s, DELETED),
            ModelUsers {
                defaults: false,
                profiles: vec![profiles::default_profile_name(&s)],
            }
        );
    }

    #[test]
    fn an_empty_id_has_no_users() {
        let mut s = defaults_with("");
        s.profiles.push(profile(&s, "profile_1", "Work", None));
        assert_eq!(speech_model_users(&s, ""), users(false, &[]));
    }
}
