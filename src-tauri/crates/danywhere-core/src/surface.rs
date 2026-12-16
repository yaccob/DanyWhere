//! DanyWhere: the port through which the core and the adapters show things
//! outside the main window: the recording overlay and the tray.
//!
//! Logic calls a [`Surface`] and knows nothing of Tauri or of the windows.
//! The app's surface (`app_surface`) calls the overlay's and the tray's own
//! functions, which keep the main thread, the order of what the overlay
//! shows and its timers to themselves; a test passes a
//! `testing::RecordingSurface` and looks at what was asked for.
//!
//! These are requests to the interface, not reports of what changed: those
//! go to the frontend through `events::EventSink`.

use crate::app_profiles::OverlayProfile;
use crate::collected_pill::DictationPieces;
use crate::notices::Notice;
use crate::overlay_look::DictationSelection;
use crate::server_sign::SignRun;
use crate::settings::AppSettings;
use crate::tray_state::TrayIconState;
use std::time::Duration;

/// The overlay and the tray, as the core and the adapters use them. Every
/// method returns at once and may be called from any thread.
pub trait Surface: Send + Sync {
    // --- Whether a dictation runs, and the tray ---

    /// Whether a dictation is recording, transcribing or delivering: the
    /// coordinator's phase (`DictationPhase::in_progress`).
    fn dictation_in_progress(&self) -> bool;
    /// Whether a dictation is recording, transcribing or done, as the tray
    /// shows the coordinator's phase (`DictationPhase::tray`).
    fn dictation_phase(&self) -> TrayIconState;
    /// Re-syncs the tray after something it shows changed.
    fn refresh_tray(&self);
    /// Rebuilds the tray menu even if nothing it shows changed.
    fn rebuild_tray_menu(&self);

    // --- The overlay ---

    /// Whether the overlay shows a recording or transcribing session, also
    /// behind a notice that will give the overlay back to it
    /// (`dictation_state::notice_return`): a short message keeps away.
    fn overlay_session_showing(&self) -> bool;
    fn show_transcribing_overlay(&self);
    fn show_processing_overlay(&self);
    /// Hides the recording overlay.
    fn hide_overlay(&self);
    /// Hides the recording overlay after `linger`'s delay, if it is still
    /// due then (`live_text_end::TextOnScreen::due`); returns at once.
    fn hide_overlay_after(&self, linger: crate::live_text_end::Linger);
    /// "On the clipboard" for `duration`.
    fn show_clipboard_notice(&self, duration: Duration);
    /// "Ready – <keys> to insert" for `duration`.
    fn show_ready_notice(&self, keys: Option<String>, duration: Duration);
    /// Hides the "ready" notice unless something else took the overlay since.
    fn hide_ready_notice(&self);
    /// "Not ready yet" for `duration`.
    fn show_not_ready_notice(&self, duration: Duration);
    /// The word list now in use (`None`: only the global list).
    fn show_word_list_notice(&self, name: Option<String>, duration: Duration);
    /// The profile now in use, with the glyph of choosing it by application.
    fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration);
    /// A notice in place of the session's overlay.
    fn show_overlay_notice(&self, notice: &Notice);
    /// Hides the overlay's notice early.
    fn dismiss_overlay_notice(&self);
    /// The profile pill of the dictation that starts, with `look`, the
    /// settings its pills take their place and style from, and the signs
    /// for `run`, the run that starts with it: the settings its audio is
    /// transcribed with, if any, and those its text goes out with
    /// (`server_sign::told`); `None`: the signs stay those of the run they
    /// are about (`DictationState::dictation_profile`).
    fn set_dictation_profile(
        &self,
        look: &AppSettings,
        profile: Option<OverlayProfile>,
        run: Option<SignRun<'_>>,
    );
    /// A redo with audio of its own runs while a dictation does: the signs
    /// are about its `run` until it ends (`None`), then the dictation's
    /// again (`DictationState::sign_aside`).
    fn sign_aside(&self, run: Option<SignRun<'_>>);
    /// Whether the dictation in progress sends context (speech bubble).
    fn set_dictation_context(&self, sends: bool);
    /// The selection read for the dictation in progress.
    fn set_dictation_selection(&self, selection: Option<DictationSelection>);
    /// How many keys typed during the dictation in progress wait for its
    /// text ("Forward typed keys", `typed_keys::Forwarding`); 0 shows none.
    fn set_waiting_keys(&self, keys: u32);
    /// The collected context's pieces in the pill of the dictation in
    /// progress, and whether they go along (`collected_pill`); `None`
    /// shows none.
    fn set_dictation_pieces(&self, pieces: Option<DictationPieces>);
    /// Places the overlay as the settings say.
    fn update_overlay_position(&self);
    /// Whether the overlay is switched on at all.
    fn set_overlay_enabled(&self, enabled: bool);
    /// The microphone levels the overlay's waveform shows.
    fn show_levels(&self, levels: &[f32]);
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::Surface;
    use crate::app_profiles::OverlayProfile;
    use crate::collected_pill::DictationPieces;
    use crate::dictation_state::DictationState;
    use crate::notices::Notice;
    use crate::overlay_look::DictationSelection;
    use crate::server_sign::{SignPort, SignRun};
    use crate::settings::AppSettings;
    use crate::tray_state::TrayIconState;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    /// A request a [`RecordingSurface`] got.
    #[derive(Clone, Debug, PartialEq)]
    pub enum SurfaceCall {
        RefreshTray,
        RebuildTrayMenu,
        ShowTranscribing,
        ShowProcessing,
        HideOverlay,
        HideOverlayAfter(crate::live_text_end::Linger),
        ClipboardNotice(Duration),
        ReadyNotice(Option<String>, Duration),
        HideReadyNotice,
        NotReadyNotice(Duration),
        WordListNotice(Option<String>, Duration),
        ProfileNotice(OverlayProfile, Duration),
        OverlayNotice(Notice),
        DismissOverlayNotice,
        DictationProfile(Option<OverlayProfile>),
        DictationContext(bool),
        DictationSelection(Option<DictationSelection>),
        WaitingKeys(u32),
        DictationPieces(Option<DictationPieces>),
        UpdateOverlayPosition,
        OverlayEnabled(bool),
        Levels(Vec<f32>),
    }

    /// A surface that keeps every request, in the order they came, and
    /// answers the questions as set.
    pub struct RecordingSurface {
        calls: Mutex<Vec<SurfaceCall>>,
        phase: Mutex<TrayIconState>,
        session_showing: AtomicBool,
        /// Where the overlay's sign of a server is told, as the app tells
        /// it ([`RecordingSurface::tell_signs_to`]); nowhere at first.
        sign: Mutex<Option<std::sync::Arc<dyn SignPort + Send + Sync>>>,
        /// The dictation state the app's overlay hands a dictation's
        /// profile and run to (`DictationState::dictation_profile`).
        state: DictationState,
    }

    impl Default for RecordingSurface {
        fn default() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                phase: Mutex::new(TrayIconState::Idle),
                session_showing: AtomicBool::new(false),
                sign: Mutex::new(None),
                state: DictationState::default(),
            }
        }
    }

    impl RecordingSurface {
        /// What was asked for since the last call.
        pub fn take(&self) -> Vec<SurfaceCall> {
            std::mem::take(&mut *self.calls.lock().unwrap_or_else(PoisonError::into_inner))
        }

        /// The dictation phase it answers with (`Idle` at first).
        pub fn set_phase(&self, phase: TrayIconState) {
            *self.phase.lock().unwrap_or_else(PoisonError::into_inner) = phase;
        }

        /// Whether it says the overlay shows a session (no at first).
        pub fn set_session_showing(&self, showing: bool) {
            self.session_showing.store(showing, Ordering::SeqCst);
        }

        /// The overlay's sign of a server is asked and told through `port`
        /// from now on, as the app's overlay asks and tells it: at each
        /// dictation profile the overlay is given, and at each
        /// [`look_at_sign`](Self::look_at_sign).
        pub fn tell_signs_to(&self, port: std::sync::Arc<dyn SignPort + Send + Sync>) {
            *self.sign.lock().unwrap_or_else(PoisonError::into_inner) = Some(port);
        }

        /// One of the tray's looks: the sign is told again where it changed.
        pub fn look_at_sign(&self) {
            if let Some(port) = self.sign_port() {
                self.state.server_sign().look(&*port);
            }
        }

        /// The profile's provider took a post-processing over from the
        /// server, as the app's way back tells it
        /// (`dictation_place::fell_back`): ➤ names that provider.
        pub fn sign_fell_back(&self) {
            if let Some(port) = self.sign_port() {
                self.state.server_sign().fell_back(&*port);
            }
        }

        /// The speech model of the run the sign is about now.
        pub fn sign_run_model(&self) -> Option<String> {
            self.state.server_sign().run_model()
        }

        fn sign_port(&self) -> Option<std::sync::Arc<dyn SignPort + Send + Sync>> {
            self.sign
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        fn push(&self, call: SurfaceCall) {
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(call);
        }
    }

    impl Surface for RecordingSurface {
        fn dictation_in_progress(&self) -> bool {
            self.dictation_phase().is_busy()
        }
        fn dictation_phase(&self) -> TrayIconState {
            *self.phase.lock().unwrap_or_else(PoisonError::into_inner)
        }
        fn refresh_tray(&self) {
            self.push(SurfaceCall::RefreshTray);
        }
        fn rebuild_tray_menu(&self) {
            self.push(SurfaceCall::RebuildTrayMenu);
        }
        fn overlay_session_showing(&self) -> bool {
            self.session_showing.load(Ordering::SeqCst)
        }
        fn show_transcribing_overlay(&self) {
            self.push(SurfaceCall::ShowTranscribing);
        }
        fn show_processing_overlay(&self) {
            self.push(SurfaceCall::ShowProcessing);
        }
        fn hide_overlay(&self) {
            self.push(SurfaceCall::HideOverlay);
        }
        fn hide_overlay_after(&self, linger: crate::live_text_end::Linger) {
            self.push(SurfaceCall::HideOverlayAfter(linger));
        }
        fn show_clipboard_notice(&self, duration: Duration) {
            self.push(SurfaceCall::ClipboardNotice(duration));
        }
        fn show_ready_notice(&self, keys: Option<String>, duration: Duration) {
            self.push(SurfaceCall::ReadyNotice(keys, duration));
        }
        fn hide_ready_notice(&self) {
            self.push(SurfaceCall::HideReadyNotice);
        }
        fn show_not_ready_notice(&self, duration: Duration) {
            self.push(SurfaceCall::NotReadyNotice(duration));
        }
        fn show_word_list_notice(&self, name: Option<String>, duration: Duration) {
            self.push(SurfaceCall::WordListNotice(name, duration));
        }
        fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration) {
            self.push(SurfaceCall::ProfileNotice(profile, duration));
        }
        fn show_overlay_notice(&self, notice: &Notice) {
            self.push(SurfaceCall::OverlayNotice(notice.clone()));
        }
        fn dismiss_overlay_notice(&self) {
            self.push(SurfaceCall::DismissOverlayNotice);
        }
        fn set_dictation_profile(
            &self,
            look: &AppSettings,
            profile: Option<OverlayProfile>,
            run: Option<SignRun<'_>>,
        ) {
            // As the app's overlay does (`overlay::set_dictation_profile`):
            // the profile only where the overlay shows with `look`.
            let Some(port) = self.sign_port() else {
                self.push(SurfaceCall::DictationProfile(profile));
                return;
            };
            if self.state.dictation_profile(look, run, &*port) {
                self.push(SurfaceCall::DictationProfile(profile));
            }
        }
        fn sign_aside(&self, run: Option<SignRun<'_>>) {
            if let Some(port) = self.sign_port() {
                self.state.sign_aside(run, &*port);
            }
        }
        fn set_dictation_context(&self, sends: bool) {
            self.push(SurfaceCall::DictationContext(sends));
        }
        fn set_dictation_selection(&self, selection: Option<DictationSelection>) {
            self.push(SurfaceCall::DictationSelection(selection));
        }
        fn set_waiting_keys(&self, keys: u32) {
            self.push(SurfaceCall::WaitingKeys(keys));
        }
        fn set_dictation_pieces(&self, pieces: Option<DictationPieces>) {
            self.push(SurfaceCall::DictationPieces(pieces));
        }
        fn update_overlay_position(&self) {
            self.push(SurfaceCall::UpdateOverlayPosition);
        }
        fn set_overlay_enabled(&self, enabled: bool) {
            self.push(SurfaceCall::OverlayEnabled(enabled));
        }
        fn show_levels(&self, levels: &[f32]) {
            self.push(SurfaceCall::Levels(levels.to_vec()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{RecordingSurface, SurfaceCall};
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_surface_takes_requests_from_any_thread_in_their_order() {
        let recording = Arc::new(RecordingSurface::default());
        let surface: Arc<dyn Surface> = recording.clone();
        std::thread::spawn(move || {
            surface.show_transcribing_overlay();
            surface.hide_overlay();
        })
        .join()
        .unwrap();
        assert_eq!(
            recording.take(),
            vec![SurfaceCall::ShowTranscribing, SurfaceCall::HideOverlay]
        );
        assert!(recording.take().is_empty());
    }

    #[test]
    fn a_dictation_is_in_progress_unless_the_tray_is_idle() {
        let surface = RecordingSurface::default();
        assert!(!surface.dictation_in_progress());
        surface.set_phase(TrayIconState::Recording);
        assert!(surface.dictation_in_progress());
        surface.set_phase(TrayIconState::Transcribing);
        assert!(surface.dictation_in_progress());
    }
}
