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
    /// "Switch Profile" found no other profile (`app_keys`).
    fn show_one_profile_notice(&self, duration: Duration);
    /// The profile now in use, with the glyph of choosing it by application.
    fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration);
    /// A notice in place of the session's overlay.
    fn show_overlay_notice(&self, notice: &Notice);
    /// A notice that couldn't take the overlay since the last dictation's
    /// still has it (its text goes in, or it lingers): it shows there once
    /// that dictation hides the overlay, if it is still active then. Says
    /// nothing at once. Decides under the same lock as the hide's look for
    /// a notice that waited: `false` where the overlay is free by now
    /// (nothing is owed, the caller shows the notice itself).
    fn owe_overlay_notice(&self, notice: &Notice) -> bool;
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
    /// A redo for the application's profile takes the place of the
    /// dictation of recording session `session` at its end: that session's
    /// run on the board of signs is `run` from now on, with `profile`,
    /// which shows while it is the newest dictation's
    /// (`DictationState::redo_at_end`). Its run's id; `None` where the
    /// overlay doesn't show.
    fn redo_at_end_sign(
        &self,
        session: u64,
        look: &AppSettings,
        profile: Option<OverlayProfile>,
        run: SignRun<'_>,
    ) -> Option<u64>;
    /// A redo outside a dictation's end begins its own run on the board of
    /// signs (`DictationState::redo_run`): with no dictation running when
    /// it looked in recording session `session`, with `outside`, its look;
    /// beside one that runs with `None`. `profile` shows only while no
    /// dictation is on the board. Its run's id, which
    /// [`Self::redo_sign_over`] ends; `None` where the overlay doesn't
    /// show.
    fn redo_sign(
        &self,
        session: u64,
        outside: Option<&AppSettings>,
        profile: Option<OverlayProfile>,
        run: SignRun<'_>,
    ) -> Option<u64>;
    /// The redo's run `run` is over, however it ended
    /// (`DictationState::redo_over`).
    fn redo_sign_over(&self, run: u64);
    /// Whether the dictation in progress sends context (speech bubble).
    fn set_dictation_context(&self, sends: bool);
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
    /// DanyWhere: a step of the work on the recording of session `session`
    /// begins now that may take `limit` at most by its own limits (a model's
    /// load, a run, a check, a post-processing): "Forward typed keys" holds
    /// what was typed that long and a little more, for that dictation alone
    /// (`typed_keys::Keeper::on_step`); `None`: a dictation begun and not
    /// named yet, the newest. Nothing by default.
    fn work_step(&self, _session: Option<u64>, _limit: Duration) {}
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::Surface;
    use crate::app_profiles::OverlayProfile;
    use crate::collected_pill::DictationPieces;
    use crate::dictation_state::DictationState;
    use crate::notices::Notice;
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
        OneProfileNotice(Duration),
        ProfileNotice(OverlayProfile, Duration),
        OverlayNotice(Notice),
        OwedOverlayNotice(Notice),
        DismissOverlayNotice,
        DictationProfile(Option<OverlayProfile>),
        DictationContext(bool),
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
        /// A recording session begins the next time it is asked whether a
        /// dictation is in progress ([`Self::begin_session_when_asked`]).
        begins_session: AtomicBool,
        /// The work's steps told ([`Surface::work_step`]), apart from the
        /// calls, in their order.
        work_steps: Mutex<Vec<ToldStep>>,
    }

    impl Default for RecordingSurface {
        fn default() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                phase: Mutex::new(TrayIconState::Idle),
                session_showing: AtomicBool::new(false),
                sign: Mutex::new(None),
                state: DictationState::default(),
                begins_session: AtomicBool::new(false),
                work_steps: Mutex::new(Vec::new()),
            }
        }
    }

    impl RecordingSurface {
        /// What was asked for since the last call.
        pub fn take(&self) -> Vec<SurfaceCall> {
            std::mem::take(&mut *self.calls.lock().unwrap_or_else(PoisonError::into_inner))
        }

        /// The dictation state behind it, whose recording sessions decide
        /// whose turn the overlay is.
        pub fn state(&self) -> &DictationState {
            &self.state
        }

        /// A dictation begins its recording session right after the next
        /// question whether one is in progress has been answered, once.
        pub fn begin_session_when_asked(&self) {
            self.begins_session.store(true, Ordering::SeqCst);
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
                self.state.server_sign().look(&self.signs(&*port));
            }
        }

        /// `port`, through which a profile shown with a change of the run
        /// that shows is kept as the app's overlay shows it
        /// ([`SurfaceCall::DictationProfile`]).
        fn signs<'a>(&'a self, port: &'a dyn SignPort) -> ShownHere<'a> {
            ShownHere {
                surface: self,
                port,
            }
        }

        /// The profile's provider took a redo's post-processing over from
        /// the server, as the app's way back tells it
        /// (`dictation_place::redo_fell_back`): ➤ names that provider.
        pub fn sign_fell_back(&self, redo: crate::server_sign::RedoSign) {
            if let Some(port) = self.sign_port() {
                self.state.redo_fell_back(redo, &self.signs(&*port));
            }
        }

        /// A redo's transcript showed whether its check of the names asks
        /// somebody, as the app tells it
        /// (`dictation_place::redo_name_check`).
        pub fn sign_name_check(
            &self,
            redo: crate::server_sign::RedoSign,
            asks: bool,
            written: Option<&crate::history_versions::StepServer>,
        ) {
            if let Some(port) = self.sign_port() {
                self.state
                    .redo_name_check(redo, asks, written, &self.signs(&*port));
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

        /// The limits of the work's steps told so far, in their order.
        pub fn work_steps(&self) -> Vec<Duration> {
            self.told_steps()
                .into_iter()
                .map(|ToldStep::Own(_, limit)| limit)
                .collect()
        }

        /// The work's steps told so far, with their sessions, in their
        /// order.
        pub fn told_steps(&self) -> Vec<ToldStep> {
            self.work_steps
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

    /// A [`SignPort`] that keeps each profile shown with a change of the
    /// run that shows as the app's overlay shows it, and asks and tells the
    /// rest through the port the test set.
    struct ShownHere<'a> {
        surface: &'a RecordingSurface,
        port: &'a dyn SignPort,
    }

    impl SignPort for ShownHere<'_> {
        fn sign_for(
            &self,
            settings: &AppSettings,
            dictation: bool,
        ) -> Option<crate::server_sign::ServerSign> {
            self.port.sign_for(settings, dictation)
        }
        fn text_for(
            &self,
            settings: &AppSettings,
            post_process: bool,
            audio: Option<&crate::server_sign::ServerSign>,
            without_word_lists: bool,
        ) -> crate::words_go::TextGoes {
            self.port
                .text_for(settings, post_process, audio, without_word_lists)
        }
        fn tell(&self, signs: &crate::server_sign::Signs) -> bool {
            self.port.tell(signs)
        }
        fn show_profile(&self, profile: Option<&OverlayProfile>) {
            self.port.show_profile(profile);
            self.surface
                .push(SurfaceCall::DictationProfile(profile.cloned()));
        }
    }

    impl Surface for RecordingSurface {
        fn dictation_in_progress(&self) -> bool {
            let busy = self.dictation_phase().is_busy();
            if self.begins_session.swap(false, Ordering::SeqCst) {
                self.state
                    .sessions()
                    .begin_for(&crate::transcription_coordinator::PhaseBoard::default());
            }
            busy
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
        fn show_one_profile_notice(&self, duration: Duration) {
            self.push(SurfaceCall::OneProfileNotice(duration));
        }
        fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration) {
            self.push(SurfaceCall::ProfileNotice(profile, duration));
        }
        fn show_overlay_notice(&self, notice: &Notice) {
            self.push(SurfaceCall::OverlayNotice(notice.clone()));
        }
        fn owe_overlay_notice(&self, notice: &Notice) -> bool {
            let showing = self.overlay_session_showing();
            if showing {
                self.push(SurfaceCall::OwedOverlayNotice(notice.clone()));
            }
            showing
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
            // the profile only where the overlay shows with `look`; with a
            // run, the board of signs shows it (`ShownHere`).
            let Some(port) = self.sign_port() else {
                self.push(SurfaceCall::DictationProfile(profile));
                return;
            };
            let with_run = run.is_some();
            if self
                .state
                .dictation_profile(look, profile.as_ref(), run, &self.signs(&*port))
                && !with_run
            {
                self.push(SurfaceCall::DictationProfile(profile));
            }
        }
        fn redo_at_end_sign(
            &self,
            session: u64,
            look: &AppSettings,
            profile: Option<OverlayProfile>,
            run: SignRun<'_>,
        ) -> Option<u64> {
            // As the app's overlay does; with no signs told anywhere, the
            // profile alone, while its session is the newest.
            let Some(port) = self.sign_port() else {
                self.state.sessions().if_current(session, || {
                    self.push(SurfaceCall::DictationProfile(profile));
                });
                return None;
            };
            self.state
                .redo_at_end(session, look, profile.as_ref(), run, &self.signs(&*port))
        }
        fn redo_sign(
            &self,
            session: u64,
            outside: Option<&AppSettings>,
            profile: Option<OverlayProfile>,
            run: SignRun<'_>,
        ) -> Option<u64> {
            // With no signs told anywhere, the profile alone, outside a
            // dictation.
            let Some(port) = self.sign_port() else {
                if outside.is_some() {
                    self.push(SurfaceCall::DictationProfile(profile));
                }
                return None;
            };
            self.state
                .redo_run(session, outside, profile.as_ref(), run, &self.signs(&*port))
        }
        fn redo_sign_over(&self, run: u64) {
            if let Some(port) = self.sign_port() {
                self.state.redo_over(run, &self.signs(&*port));
            }
        }
        fn set_dictation_context(&self, sends: bool) {
            self.push(SurfaceCall::DictationContext(sends));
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
        fn work_step(&self, session: Option<u64>, limit: Duration) {
            self.work_steps
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(ToldStep::Own(session, limit));
        }
    }

    /// A step of work as the surface was told it.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ToldStep {
        /// One of the steps of the dictation of a session
        /// ([`Surface::work_step`]).
        Own(Option<u64>, Duration),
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
