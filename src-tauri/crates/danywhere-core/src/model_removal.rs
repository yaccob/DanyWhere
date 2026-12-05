//! Deleting a speech model, which may be the one selected: the loaded model
//! is unloaded first, and the selection is emptied so that no dictation
//! loads the model again while its files go.
//!
//! DanyWhere (review of 2026-12-05, no. 33): the selection is emptied
//! under the settings' lock only while it still names the model, so a model
//! chosen while the deleted one unloads stays selected; and it is given back
//! when the delete fails, since the model is still there.

use crate::settings::{self, SettingsFile};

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
}
