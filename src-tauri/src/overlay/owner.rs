//! Who owns the overlay, as the app asks it: the overlay's now from the
//! dictation's state, the coordinator's board and the overlay's setting,
//! for a notice's end (`notice_over_on_main`) and for the question whether
//! a short message keeps away (`session_owns_overlay`, behind
//! `AppSide::overlay_session_showing`). Without a window, so tests ask it.

use danywhere_core::dictation_state::notice_return::OverlayNow;
use danywhere_core::dictation_state::DictationState;
use danywhere_core::transcription_coordinator::PhaseBoard;

/// `overlay_now` from the dictation's state, the coordinator's board and
/// the overlay's setting (`overlay_on`).
pub(super) fn overlay_now_of(
    dictation: &DictationState,
    board: &PhaseBoard,
    overlay_on: bool,
) -> OverlayNow {
    OverlayNow::of(
        dictation.sessions(),
        board,
        dictation.overlay_look().enabled(overlay_on),
    )
}

/// `session_owns_overlay` from whether a session's overlay shows
/// (`session_showing`) and what [`overlay_now_of`] reads.
pub(super) fn owns_overlay(
    session_showing: bool,
    dictation: &DictationState,
    board: &PhaseBoard,
    overlay_on: bool,
) -> bool {
    session_showing
        || dictation
            .notice_return()
            .holds_overlay(overlay_now_of(dictation, board, overlay_on))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{look_of, LIVE_NOTICE_STATE};
    use danywhere_core::dictation_state::notice_return::{AfterNotice, NoticeEnd};
    use danywhere_core::transcription_coordinator::{DictationPhase, FlowStep};

    /// A coordinator that never does anything: only its board is read.
    struct Idle;

    impl danywhere_core::transcription_coordinator::EffectRunner for Idle {
        fn start(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
            true
        }
        fn stop(
            &mut self,
            _binding_id: &str,
            _hotkey: &str,
            _end: &danywhere_core::end_keys::EndChoice,
        ) {
        }
        fn discard(&mut self, _binding_id: &str) {}
        fn phase(&mut self, _phase: danywhere_core::transcription_coordinator::RecordingPhase) {}
        fn phase_changed(&mut self, _from: DictationPhase, _to: DictationPhase) {}
        fn cancel(&mut self, _cancelling: &danywhere_core::transcription_coordinator::Cancelling) {}
        fn roles(&mut self, _binding_id: &str) -> danywhere_core::start_keys::Roles {
            Default::default()
        }
    }

    /// An app on Tauri's mock runtime with the dictation's state and a
    /// coordinator whose board the test publishes on.
    fn app() -> (tauri::App<tauri::test::MockRuntime>, PhaseBoard) {
        use tauri::Manager;
        let app = tauri::test::mock_builder()
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app");
        let coordinator =
            danywhere_core::transcription_coordinator::TranscriptionCoordinator::with_runner(Idle);
        let board = coordinator.phase_board();
        app.manage(coordinator);
        app.manage(DictationState::default());
        (app, board)
    }

    /// A start the coordinator published before its session began, asked
    /// through the app's own wiring (`session_owns_overlay`, which
    /// `AppSide::overlay_session_showing` calls, and
    /// `begin_recording_session`, which `dictation_start` calls): no
    /// recording owns the overlay then, so the start's refusal shows
    /// there, and a notice that ends meanwhile gives back no old Live
    /// panel. The last dictation's overlay, still shown while its text goes
    /// in, is the one the refusal waits for.
    #[test]
    fn a_start_before_its_session_owns_no_overlay_through_the_app_s_wiring() {
        crate::overlay::update_overlay_enabled_cache(true);
        let (app, board) = app();
        let handle = app.handle();
        let dictation = crate::app_ports::dictation_state(handle);
        board.publish(DictationPhase::Starting);
        let session = crate::actions::begin_recording_session(handle);
        let returns = dictation.notice_return();
        returns.showed(look_of("streaming", session));
        board.publish(DictationPhase::Recording {
            locked: false,
            shown: true,
        });
        returns.showed(look_of(LIVE_NOTICE_STATE, session));
        assert!(crate::overlay::session_owns_overlay(handle), "its notice");
        board.publish(DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: false,
        });
        board.publish(DictationPhase::Idle);
        // The next start, published, its session not begun, while the last
        // dictation's overlay still shows (its text goes in): the overlay
        // is that dictation's, so the start's refusal is owed to it.
        board.publish(DictationPhase::Starting);
        crate::overlay::set_session_showing_for_test(true);
        assert!(crate::overlay::session_owns_overlay(handle), "still shown");
        // Once it is hidden, no recording owns it.
        crate::overlay::set_session_showing_for_test(false);
        assert!(!crate::overlay::session_owns_overlay(handle));
        let after = returns.notice_over(
            NoticeEnd::Closed,
            overlay_now_of(&dictation, &crate::app_surface::phase_board(handle), true),
            |_| panic!("no old panel comes back"),
        );
        assert_eq!(after, AfterNotice::Hide);
        // The session, begun, is the board's start.
        let begun = crate::actions::begin_recording_session(handle);
        assert_eq!(dictation.sessions().begun().start, board.start());
        assert_eq!(dictation.sessions().current(), begun);
    }
}
