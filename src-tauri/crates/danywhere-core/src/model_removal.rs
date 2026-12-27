//! Deleting a speech model, which may be the one selected: the loaded model
//! is unloaded first, and the selection is emptied so that no dictation
//! loads the model again while its files go.
//!
//! DanyWhere (review of 2026-12-05, no. 33): the selection is emptied
//! under the settings' lock only while it still names the model, so a model
//! chosen while the deleted one unloads stays selected; and it is given back
//! when the delete fails, since the model is still there.
//!
//! While the settings use a server, a chosen model of the catalog stays
//! chosen: only its files here go, and the server holds it without them,
//! by the rule of the start (`server_dictation::keeps_selection_without_files`),
//! unless the server's offer is known and doesn't have the model
//! (`server_dictation::keeps_selection_at_delete`).
//!
//! Before a delete, [`speech_model_users`] says who dictates with the model,
//! so that the question can name them.

use serde::Serialize;
use specta::Type;

use crate::catalog::catalog_id;
use crate::model_choice::{model_of, stays_here};
use crate::profiles::{self, DEFAULT_PROFILE_ID};
use crate::settings::{self, AppSettings, SettingsFile};
use crate::speech_server::ServerLink;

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
    /// Deleting the model's files keeps it chosen, for the server the
    /// settings use to hold (`server_dictation::keeps_selection_at_delete`).
    pub server_keeps: bool,
    /// Some of them chose it for this computer (`model_choice`): it stays
    /// their choice, and they can't dictate until it is here again or they
    /// choose another.
    pub here: bool,
}

/// Who dictates with speech model `model_id`, whichever place they chose it
/// for (see [`ModelUsers`]); the
/// values of what is in use are its flat fields, its latest. `link` is the
/// link to the server in use, if there is one, whose offer says whether
/// the choice stays.
pub fn speech_model_users(
    settings: &AppSettings,
    link: Option<&dyn ServerLink>,
    model_id: &str,
) -> ModelUsers {
    let model_id = model_of(model_id);
    if model_id.is_empty() {
        return ModelUsers::default();
    }
    let choice_of = |id: &str| {
        profiles::values_of(settings, id)
            .map(|values| values.selected_model)
            .filter(|choice| model_of(choice) == model_id)
    };
    let dictates_with = |id: &str| choice_of(id).is_some();
    let layers = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(settings.profiles.iter().map(|profile| profile.id.as_str()));
    let default_name = profiles::default_profile_name(settings);
    ModelUsers {
        defaults: dictates_with(DEFAULT_PROFILE_ID),
        profiles: settings
            .profiles
            .iter()
            .filter(|profile| profile.own.contains(SELECTED_MODEL) && dictates_with(&profile.id))
            .map(|profile| profiles::display_name(profile, &default_name))
            .collect(),
        server_keeps: catalog_id(model_id).is_some()
            && crate::server_dictation::keeps_selection_at_delete(settings, link, model_id),
        here: layers
            .filter_map(choice_of)
            .any(|choice| stays_here(&choice)),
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
    /// The link to the server in use, if there is one, whose offer says
    /// whether a chosen model stays chosen without its files.
    fn server_link(&self) -> Option<&dyn ServerLink>;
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
    let stored = settings::load(file);
    let model_id = model_of(model_id);
    if model_of(&stored.selected_model) != model_id {
        return removal.delete(model_id);
    }
    removal.ensure_unlocked()?;
    removal.unload()?;
    // DanyWhere: while the settings use a server, a model of the catalog
    // stays chosen without its files here, by the start's rule, also while
    // the server is away for a moment; only the files go. A server whose
    // offer is known and lacks the model keeps nothing. One chosen for this
    // computer stays chosen in any case (`model_choice`).
    let link = removal.server_link();
    if crate::server_dictation::keeps_selection_at_delete(&stored, link, &stored.selected_model) {
        return removal.delete(model_id);
    }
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
    use crate::speech_server::testing::{offered, FakeLink};
    use crate::speech_server::ServerDown;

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
        link: Option<FakeLink>,
    }

    impl ModelRemoval for FakeRemoval<'_> {
        fn server_link(&self) -> Option<&dyn ServerLink> {
            self.link.as_ref().map(|link| link as &dyn ServerLink)
        }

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

    /// A settings file with `selected` as the selected model and a
    /// DanyWhere server in use.
    fn file_with_server_selecting(selected: &str) -> MemoryFile {
        let file = file_selecting(selected);
        settings::update(&file, |settings| {
            settings.server_address = "wss://studio.example:8443".to_string();
            settings.server_enabled = true;
            Ok(())
        })
        .expect("stored");
        file
    }

    /// DanyWhere: the files here of a chosen model go, the choice stays
    /// while the settings use a server, by the rule of the start
    /// (`server_dictation::keeps_selection_without_files`), also while the
    /// server is away for a moment: the server holds it without them.
    #[test]
    fn deleting_the_files_of_a_chosen_model_keeps_the_choice_while_a_server_is_in_use() {
        let model = catalog_model();
        let file = file_with_server_selecting(model);
        let removal = FakeRemoval::default();
        delete_model(&file, &removal, model).expect("deleted");
        assert_eq!(
            *removal.calls.lock().unwrap(),
            ["ensure unlocked", "unload", &format!("delete {model}")]
        );
        assert_eq!(selected(&file), model);
    }

    /// A model of the catalog, by the id the app knows it under.
    fn catalog_model() -> &'static str {
        crate::catalog::app_model_id("parakeet-ultra").expect("in the catalog")
    }

    /// A file of the user's is no model a server holds, and an empty choice
    /// would be the server's to fill: it stays, and says what is missing.
    #[test]
    fn deleting_a_chosen_file_of_the_users_keeps_the_choice_where_a_server_is_used() {
        const OWN: &str = "my-finetune.gguf";
        for (file, left) in [
            (file_with_server_selecting(OWN), OWN),
            (file_selecting(OWN), ""),
        ] {
            let removal = FakeRemoval::default();
            delete_model(&file, &removal, OWN).expect("deleted");
            assert_eq!(selected(&file), left);
        }
    }

    /// Chosen for this computer (`model_choice`), a model stays chosen
    /// without its files, server or not, and the question before says who
    /// chose it so.
    #[test]
    fn deleting_a_model_chosen_here_keeps_the_choice() {
        let id = crate::catalog::app_model_id("parakeet-ultra").expect("in the catalog");
        let here = crate::model_choice::on_this_computer(id);
        for file in [file_with_server_selecting(&here), file_selecting(&here)] {
            let users = speech_model_users(&settings::load(&file), None, id);
            assert!(users.defaults && users.here);
            let removal = FakeRemoval::default();
            delete_model(&file, &removal, id).expect("deleted");
            assert_eq!(selected(&file), here);
            let calls = removal.calls.lock().unwrap();
            assert_eq!(calls.last(), Some(&format!("delete {id}")));
        }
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
            ..ModelUsers::default()
        }
    }

    /// The id a server knows a model of the catalog under.
    fn catalog_id_of(model: &str) -> &str {
        crate::catalog::catalog_id(model).expect("in the catalog")
    }

    /// Situation c: the server's offer is known and lacks the chosen model,
    /// which this computer transcribed. Deleting its files empties the
    /// choice as before there were servers: nobody would transcribe with it.
    #[test]
    fn deleting_a_chosen_model_the_servers_known_offer_lacks_empties_the_choice() {
        let model = catalog_model();
        let file = file_with_server_selecting(model);
        let link = FakeLink::default();
        link.connected(vec![offered("qwen3-asr-1.7b", false, true)]);
        let removal = FakeRemoval {
            link: Some(link),
            ..FakeRemoval::default()
        };
        delete_model(&file, &removal, model).expect("deleted");
        assert_eq!(selected(&file), "");
    }

    /// The server offers the chosen model, or its offer isn't known right
    /// now (away for a moment, still connecting): the choice stays.
    #[test]
    fn deleting_a_chosen_model_the_server_offers_or_may_offer_keeps_the_choice() {
        let model = catalog_model();
        let offering = FakeLink::default();
        offering.connected(vec![offered(catalog_id_of(model), false, true)]);
        let away = FakeLink::default();
        away.down_for(ServerDown::Unreachable);
        let connecting = FakeLink::default();
        connecting.set();
        for (what, link) in [
            ("offers it", Some(offering)),
            ("away", Some(away)),
            ("connecting", Some(connecting)),
            ("no link", None),
        ] {
            let file = file_with_server_selecting(model);
            let removal = FakeRemoval {
                link,
                ..FakeRemoval::default()
            };
            delete_model(&file, &removal, model).expect("deleted");
            assert_eq!(selected(&file), model, "{what}");
        }
    }

    /// The question and the delete give one answer: in situation c the
    /// question doesn't say that the server keeps transcribing.
    #[test]
    fn the_users_say_no_server_keeps_a_model_its_known_offer_lacks() {
        let model = catalog_model();
        let mut s = defaults_with(model);
        s.server_address = "wss://studio.example:8443".to_string();
        s.server_enabled = true;
        let link = FakeLink::default();
        link.connected(vec![offered("qwen3-asr-1.7b", false, true)]);
        assert!(!speech_model_users(&s, Some(&link), model).server_keeps);
        // Offered for the live preview only: no whole recordings.
        link.connected(vec![offered(catalog_id_of(model), true, false)]);
        assert!(!speech_model_users(&s, Some(&link), model).server_keeps);
        link.connected(vec![offered(catalog_id_of(model), false, true)]);
        assert!(speech_model_users(&s, Some(&link), model).server_keeps);
        link.down_for(ServerDown::Unreachable);
        assert!(speech_model_users(&s, Some(&link), model).server_keeps);
    }

    /// The question says whether the choice stays after the delete: while
    /// the settings use a server, for a model of the catalog.
    #[test]
    fn the_users_say_whether_a_server_keeps_the_choice() {
        let model = catalog_model();
        let mut s = defaults_with(model);
        assert!(!speech_model_users(&s, None, model).server_keeps);
        s.server_address = "wss://studio.example:8443".to_string();
        s.server_enabled = true;
        assert!(speech_model_users(&s, None, model).server_keeps);
        assert!(!speech_model_users(&s, None, "my-finetune.gguf").server_keeps);
    }

    #[test]
    fn a_model_nobody_dictates_with_has_no_users() {
        let mut s = defaults_with(OTHER);
        s.profiles.push(profile(&s, "profile_1", "Work", None));
        s.profiles
            .push(profile(&s, "profile_2", "Home", Some("canary-1b-v2")));
        assert_eq!(speech_model_users(&s, None, DELETED), users(false, &[]));
    }

    #[test]
    fn the_defaults_model_names_the_defaults_and_not_the_profiles_following_them() {
        let mut s = defaults_with(DELETED);
        s.profiles.push(profile(&s, "profile_1", "Work", None));
        s.profiles.push(profile(&s, "profile_2", "Home", None));
        assert_eq!(speech_model_users(&s, None, DELETED), users(true, &[]));
    }

    #[test]
    fn a_profiles_own_model_names_that_profile() {
        let mut s = defaults_with(OTHER);
        s.profiles
            .push(profile(&s, "profile_1", "Work", Some(DELETED)));
        s.profiles.push(profile(&s, "profile_2", "Home", None));
        assert_eq!(
            speech_model_users(&s, None, DELETED),
            users(false, &["Work"])
        );
        assert_eq!(speech_model_users(&s, None, OTHER), users(true, &[]));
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
            speech_model_users(&s, None, DELETED),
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
        assert_eq!(
            speech_model_users(&s, None, DELETED),
            users(true, &["Work"])
        );
    }

    /// What is in use has its latest values in the flat fields.
    #[test]
    fn the_profile_in_use_counts_with_its_latest_model() {
        let mut s = defaults_with(OTHER);
        s.profiles
            .push(profile(&s, "profile_1", "Work", Some(OTHER)));
        s.active_profile_id = "profile_1".to_string();
        s.selected_model = DELETED.to_string();
        assert_eq!(
            speech_model_users(&s, None, DELETED),
            users(false, &["Work"])
        );
        assert_eq!(speech_model_users(&s, None, OTHER), users(true, &[]));
    }

    /// With the defaults in use, their latest model is the flat one.
    #[test]
    fn the_defaults_in_use_count_with_their_latest_model() {
        let mut s = defaults_with(OTHER);
        s.selected_model = DELETED.to_string();
        assert_eq!(speech_model_users(&s, None, DELETED), users(true, &[]));
        assert_eq!(speech_model_users(&s, None, OTHER), users(false, &[]));
    }

    /// A profile from before the defaults has no name of its own and is
    /// shown under the defaults' name, as everywhere else.
    #[test]
    fn a_profile_without_a_name_is_named_as_elsewhere() {
        let mut s = defaults_with(OTHER);
        s.profiles.push(profile(&s, "profile_1", "", Some(DELETED)));
        assert_eq!(
            speech_model_users(&s, None, DELETED),
            ModelUsers {
                defaults: false,
                profiles: vec![profiles::default_profile_name(&s)],
                ..ModelUsers::default()
            }
        );
    }

    #[test]
    fn an_empty_id_has_no_users() {
        let mut s = defaults_with("");
        s.profiles.push(profile(&s, "profile_1", "Work", None));
        assert_eq!(speech_model_users(&s, None, ""), users(false, &[]));
    }
}
