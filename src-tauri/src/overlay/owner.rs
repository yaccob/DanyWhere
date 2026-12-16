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

    /// A start the coordinator published before its session began: the
    /// app's own wiring (`AppSide::overlay_session_showing` through
    /// `session_owns_overlay`, the session begun by `actions`) says that
    /// no recording owns the overlay, so the start's refusal shows there,
    /// and a notice that ends meanwhile gives back no old Live panel.
    #[test]
    fn a_start_before_its_session_owns_no_overlay_through_the_app_s_wiring() {
        let dictation = DictationState::default();
        let board = PhaseBoard::default();
        board.publish(DictationPhase::Starting);
        let session = dictation.sessions().begin_for(&board);
        let returns = dictation.notice_return();
        returns.showed(look_of("streaming", session));
        board.publish(DictationPhase::Recording {
            locked: false,
            shown: true,
        });
        returns.showed(look_of(LIVE_NOTICE_STATE, session));
        assert!(owns_overlay(false, &dictation, &board, true), "its notice");
        board.publish(DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: false,
        });
        board.publish(DictationPhase::Idle);
        // The next start, published, its session not begun.
        board.publish(DictationPhase::Starting);
        assert!(!owns_overlay(false, &dictation, &board, true));
        let after = returns.notice_over(
            NoticeEnd::Closed,
            overlay_now_of(&dictation, &board, true),
            |_| panic!("no old panel comes back"),
        );
        assert_eq!(after, AfterNotice::Hide);
        // The session is begun with the coordinator's board.
        let actions = include_str!("../actions.rs");
        let begin = &actions[actions
            .find("pub(crate) fn begin_recording_session(")
            .expect("begin_recording_session")..];
        let begin = &begin[..begin.find("\n}\n").expect("its end")];
        assert!(begin.contains(".begin_for(&crate::app_surface::phase_board(app))"));
    }
}
