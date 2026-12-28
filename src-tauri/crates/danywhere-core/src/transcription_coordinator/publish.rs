//! What the coordinator thread tells after each step: the dictation's phase,
//! on the board and to the runner once per change, the state a key holds the
//! recording in ([`PhaseBoard::end_if_let_go`]) and the workflow the
//! recording follows.

use super::*;

/// DanyWhere: the phase the coordinator thread published last, and the
/// board it publishes on.
#[derive(Debug, Clone, Default)]
pub(super) struct Reported {
    phase: DictationPhase,
    board: PhaseBoard,
    /// The workflow last told as followed ([`EffectRunner::workflow_followed`]).
    followed: Option<crate::workflow::Followed>,
    /// The circles and keys last told ([`EffectRunner::stands`]).
    standing: Standing,
    /// The offer of "Insert" last told ([`EffectRunner::insert_offered`]).
    pub(super) offer: Option<u32>,
    /// The run by the workflow's rules, which only reckons along.
    pub(super) beside: super::by_rules::beside::Beside,
}

impl Reported {
    pub(super) fn on(board: PhaseBoard) -> Self {
        Self {
            phase: DictationPhase::Idle,
            board,
            followed: None,
            standing: Standing::default(),
            offer: None,
            beside: super::by_rules::beside::Beside::default(),
        }
    }

    /// The run by the workflow's rules after its last step, while a key holds
    /// its recording ([`PhaseBoard::end_if_let_go`]).
    pub(super) fn keep_rules(&self, rules: &super::by_rules::ByRules) {
        self.board.keep_rules(rules);
    }

    /// The same on a board of its own.
    #[cfg(test)]
    pub(super) fn moves_to(&mut self, board: PhaseBoard) {
        self.board = board;
    }

    /// After a clean-up that panicked: idle, as the machine starts over,
    /// without telling anyone.
    pub(super) fn forget(&mut self) {
        self.phase = DictationPhase::Idle;
        self.board.set(DictationPhase::Idle);
    }
}

/// DanyWhere: publishes the phase after a step: on the board, and to the
/// runner once per change ([`EffectRunner::phase_changed`]).
pub(super) fn publish_phase(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
) {
    reported.board.keep_held(state);
    publish_standing(runner, state, reported);
    announce(runner, reported, state.phase());
    if state.follow.followed() != reported.followed {
        reported.followed = state.follow.followed();
        runner.workflow_followed(reported.followed.clone());
    }
    publish_offer(runner, state, reported, false);
}

/// DanyWhere: tells the runner which circle without a recording applies and
/// the keys down, where either changed.
pub(super) fn publish_standing(
    runner: &mut impl EffectRunner,
    state: &CoordinatorState,
    reported: &mut Reported,
) {
    let standing = state.follow.standing();
    if standing != reported.standing {
        reported.standing = standing;
        runner.stands(&reported.standing);
    }
}

/// DanyWhere: publishes `phase` if it is a change: on the board, and to
/// the runner.
pub(super) fn announce(
    runner: &mut impl EffectRunner,
    reported: &mut Reported,
    phase: DictationPhase,
) {
    if phase != reported.phase {
        let from = std::mem::replace(&mut reported.phase, phase);
        reported.board.set(phase);
        runner.phase_changed(from, phase);
    }
}

/// DanyWhere: publishes `phase`, the first of a start, unless an update's
/// install holds starts off; whether the start may go on.
pub(super) fn claim_start(
    runner: &mut impl EffectRunner,
    reported: &mut Reported,
    phase: DictationPhase,
) -> bool {
    if phase == reported.phase {
        return true;
    }
    if !reported.board.claim_start(phase) {
        return false;
    }
    let from = std::mem::replace(&mut reported.phase, phase);
    runner.phase_changed(from, phase);
    true
}
