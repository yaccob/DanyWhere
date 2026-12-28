//! DanyWhere: the one-time offer to dictate on DanyWhere's server, for an
//! installation from before it (`danywhere_core::server_offer`; the user's
//! 298 b, points 2 and 4): whether it is due at this start and how much the
//! box to delete the downloaded speech models frees, that it was shown, and
//! the box's choice, which the app carries out once the person dictates
//! with the server's model (`crate::server_model_choice`).

use std::path::Path;
use std::sync::Arc;

use danywhere_core::server_dictation::ServerCredential;
use danywhere_core::server_offer::{self, Downloaded};
use danywhere_core::speech_here::SpeechHere;
use danywhere_transcription::model::ModelManager;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

/// The offer as the start screen shows it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ServerOffer {
    /// How many speech models the box deletes; none: no box.
    pub models: u32,
    /// What they take on disk now, in MB (1024 × 1024 bytes), rounded up.
    pub size_mb: u64,
    /// Whether speech models run on this computer, and if not, why: the
    /// offer says so there (the user's 172 a).
    pub speech_here: SpeechHere,
}

/// The offer, where it is due at this start (`server_offer::due`); `None`
/// otherwise. Asking doesn't mark it shown.
#[tauri::command]
#[specta::specta]
pub fn get_server_offer(app: AppHandle) -> Option<ServerOffer> {
    let settings = crate::settings_store::get_settings(&app);
    let credential = crate::server_signin::app::sign_ins(&app)
        .map(|sign_ins| sign_ins.credential_for(&settings.sharplight_address))
        .unwrap_or(ServerCredential::Nothing);
    let here = crate::local_llm::engine::speech_here();
    if !server_offer::due(&settings, credential, here) {
        return None;
    }
    let models = app.try_state::<Arc<ModelManager>>()?;
    let of_steps = danywhere_core::step_models::of_every_layer(&settings);
    let removable = server_offer::removable(&settings, &downloaded(&models), &of_steps, false);
    let bytes: u64 = removable
        .iter()
        .filter_map(|id| models.get_model_path(id).ok())
        .map(|path| size_on_disk(&path))
        .sum();
    Some(ServerOffer {
        models: removable.len() as u32,
        size_mb: bytes.div_ceil(1024 * 1024),
        speech_here: here,
    })
}

/// The offer is on screen: never again by itself.
#[tauri::command]
#[specta::specta]
pub fn server_offer_shown(app: AppHandle) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        server_offer::seen(settings);
        Ok(())
    })
    .map(|_| ())
}

/// The box's choice, sent when the person starts the sign-in from the offer
/// or leaves it: `true` deletes the downloaded speech models once the person
/// dictates with the server's model.
#[tauri::command]
#[specta::specta]
pub fn remove_models_once_on_server(app: AppHandle, remove: bool) -> Result<(), String> {
    crate::settings_store::update_settings(&app, |settings| {
        settings.remove_models_on_server = remove;
        Ok(())
    })
    .map(|_| ())
}

/// The speech models with files here, as the model list knows them.
pub fn downloaded(models: &ModelManager) -> Vec<Downloaded> {
    models
        .get_available_models()
        .into_iter()
        .filter(|model| model.is_downloaded)
        .map(|model| Downloaded {
            id: model.id,
            custom: model.is_custom,
        })
        .collect()
}

/// What `path` takes on disk: a file's length (behind a link, the file it
/// points to: the download cache's blob), or a folder's files together.
fn size_on_disk(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| size_on_disk(&entry.path()))
                    .sum()
            })
            .unwrap_or(0),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_counts_its_files_and_a_link_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let blob = dir.path().join("blob");
        std::fs::write(&blob, vec![0u8; 3000]).unwrap();
        let inner = dir.path().join("model");
        std::fs::create_dir(&inner).unwrap();
        std::fs::write(inner.join("a.gguf"), vec![0u8; 1000]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&blob, inner.join("b.gguf")).unwrap();
        #[cfg(unix)]
        assert_eq!(size_on_disk(&inner), 4000);
        assert_eq!(size_on_disk(&blob), 3000);
        assert_eq!(size_on_disk(&dir.path().join("missing")), 0);
    }
}
