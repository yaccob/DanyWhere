//! The parts of the app that run beside the core: the speech model, the
//! microphone and the registered shortcuts (layer rework, strand W4b). A
//! change of the profile values in use decides what they must do
//! (`profile_effects`); the app does it (`app_machinery`), a test records it
//! ([`testing::RecordingMachinery`]).

use crate::settings::AppSettings;

/// What the microphone does after a change of the values in use, in this
/// order: closing comes first and opening last, so the stream opens once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicrophoneStep {
    /// Open the microphone only for a dictation.
    OnDemand,
    /// Open the stream again, if it is open, with these values.
    Reopen {
        channel: Option<u16>,
        take_headset: bool,
    },
    /// Keep the microphone open between dictations.
    AlwaysOn,
}

/// The app's machinery as the core sees it.
pub trait Machinery: Send + Sync {
    /// Loads speech model `id` in the background; the tray shows the
    /// result.
    fn load_model(&self, id: &str);
    /// Runs `steps` in their order on a thread of their own: opening a
    /// device can take seconds.
    fn run_microphone_steps(&self, steps: Vec<MicrophoneStep>);
    /// Registers the shortcuts of the profile that applies now, after the
    /// values in use changed from `before` to `after` (which also covers
    /// the post-processing shortcuts).
    fn sync_profile_shortcuts(&self, before: &AppSettings, after: &AppSettings);
    /// Registers the post-processing shortcuts that `settings` call for.
    fn sync_post_process_shortcuts(&self, settings: &AppSettings);
}

/// A fake for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{Machinery, MicrophoneStep};
    use crate::settings::AppSettings;
    use std::sync::{Mutex, PoisonError};

    /// What a [`RecordingMachinery`] was asked to do.
    #[derive(Debug, Clone, PartialEq)]
    pub enum MachineryCall {
        LoadModel(String),
        Microphone(Vec<MicrophoneStep>),
        /// The model in use before and after.
        SyncProfileShortcuts(String, String),
        /// The profile in use.
        SyncPostProcessShortcuts(String),
    }

    /// Keeps every request, in the order they came.
    #[derive(Default)]
    pub struct RecordingMachinery(Mutex<Vec<MachineryCall>>);

    impl RecordingMachinery {
        /// What was asked since the last call.
        pub fn take(&self) -> Vec<MachineryCall> {
            std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
        }

        fn push(&self, call: MachineryCall) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(call);
        }
    }

    impl Machinery for RecordingMachinery {
        fn load_model(&self, id: &str) {
            self.push(MachineryCall::LoadModel(id.to_string()));
        }
        fn run_microphone_steps(&self, steps: Vec<MicrophoneStep>) {
            self.push(MachineryCall::Microphone(steps));
        }
        fn sync_profile_shortcuts(&self, before: &AppSettings, after: &AppSettings) {
            self.push(MachineryCall::SyncProfileShortcuts(
                before.selected_model.clone(),
                after.selected_model.clone(),
            ));
        }
        fn sync_post_process_shortcuts(&self, settings: &AppSettings) {
            self.push(MachineryCall::SyncPostProcessShortcuts(
                settings.active_profile_id.clone(),
            ));
        }
    }
}
