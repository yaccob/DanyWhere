//! DanyWhere: the app's side of the core's ports added in strand W4b of the
//! backend rework: where notices go ([`NoticeStoreHost`]) and the machinery
//! beside the core ([`Machinery`]: speech model, microphone, shortcuts).
//! Each method does what the core modules did themselves before, with the
//! app's state.

use std::sync::Arc;

use tauri::Manager;

use crate::app_ports::AppSide;

use crate::app_surface::SurfaceExt;
use danywhere_audio::recorder::{AudioRecordingManager, MicrophoneMode};
use danywhere_core::machinery::{Machinery, MicrophoneStep};
use danywhere_core::notices::{NoticeStore, NoticeStoreHost};
use danywhere_core::settings::AppSettings;

impl NoticeStoreHost for AppSide {
    fn notice_store(&self) -> &NoticeStore {
        self.0.state::<NoticeStore>().inner()
    }
}

impl Machinery for AppSide {
    fn load_model(&self, id: &str) {
        let app = self.0.clone();
        let model_id = id.to_string();
        std::thread::spawn(move || {
            let by = crate::server_model_choice::ChosenBy::Before;
            if let Err(e) = crate::commands::models::switch_active_model(&app, &model_id, by) {
                let model = danywhere_core::model_choice::for_log(&model_id);
                log::warn!("Profile values: could not load model {model}: {e}");
            }
            app.refresh_tray();
        });
    }

    fn run_microphone_steps(&self, steps: Vec<MicrophoneStep>) {
        let rm = self.0.state::<Arc<AudioRecordingManager>>().inner().clone();
        let spawned = std::thread::Builder::new()
            .name("profile-microphone".into())
            .spawn(move || {
                for step in steps {
                    match step {
                        MicrophoneStep::OnDemand | MicrophoneStep::AlwaysOn => {
                            let mode = if step == MicrophoneStep::AlwaysOn {
                                MicrophoneMode::AlwaysOn
                            } else {
                                MicrophoneMode::OnDemand
                            };
                            if let Err(e) = rm.update_mode(mode) {
                                log::warn!("Profile switch: microphone mode not changed: {e}");
                            }
                        }
                        MicrophoneStep::Reopen {
                            channel,
                            take_headset,
                        } => {
                            if let Err(e) = rm.use_profile_microphone(channel, take_headset) {
                                log::warn!("Profile switch: microphone not reopened: {e}");
                            }
                        }
                    }
                }
            });
        if let Err(e) = spawned {
            log::warn!("Profile switch: could not start the microphone thread: {e}");
        }
    }

    fn sync_profile_shortcuts(&self, before: &AppSettings, after: &AppSettings) {
        crate::shortcut::profile_sync::sync_profile_shortcuts(&self.0, before, after);
    }

    fn sync_post_process_shortcuts(&self, settings: &AppSettings) {
        crate::shortcut::sync_post_process_shortcuts(&self.0, settings);
    }
}
