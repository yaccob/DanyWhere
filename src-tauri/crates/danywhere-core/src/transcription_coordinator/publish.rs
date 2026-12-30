//! What the coordinator thread carries out ([`run_effect`]) and tells after
//! each step: the dictation's phase, on the board and to the runner once per
//! change, the state a key holds the recording in
//! ([`PhaseBoard::end_if_let_go`]) and the workflow the recording follows.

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

/// Carries `effect` out, and tells what goes with it.
pub(super) fn run_effect(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    effect: Effect,
) {
    state.follow.saw(&effect);
    reported.beside.saw(&effect);
    // What is registered follows the keys down, so they are told before a
    // start or an end changes what is wanted.
    publish_standing(runner, state, reported);
    publish_offer(runner, state, reported, true);
    match effect {
        Effect::Start {
            binding_id,
            hotkey_string,
        } => {
            // DanyWhere: the start shows from its beginning, before the
            // microphone opens (the tray did so before the phase existed),
            // unless an update's restart holds starts off.
            if !claim_start(runner, reported, DictationPhase::Starting) {
                runner.start_held(&binding_id);
                state.on_start_result(&binding_id, false);
                runner.phase(RecordingPhase::StartFailed);
                return;
            }
            runner.hold_back_server_audio(state.held_back.is_some());
            let started = runner.start(&binding_id, &hotkey_string);
            state.on_start_result(&binding_id, started);
            // DanyWhere: a start that failed was heard all the same.
            runner.phase(if started {
                RecordingPhase::Started
            } else {
                RecordingPhase::StartFailed
            });
        }
        Effect::Stop {
            binding_id,
            hotkey_string,
            end,
            ..
        } => {
            let end = state.follow.in_the_dictations_ids(end);
            runner.stop(&binding_id, &hotkey_string, &end);
            runner.phase(RecordingPhase::Stopped);
        }
        Effect::Discard { binding_id } => {
            let overlay_shows = runner.overlay_shows();
            runner.discard(&binding_id);
            runner.phase(RecordingPhase::Cancelled);
            runner.recording_cancelled();
            // Only a hold shortcut alone released too soon is discarded.
            runner.held_too_short(&binding_id, overlay_shows);
        }
        Effect::BeginInstruction {
            binding_id,
            instruction_id,
            pressed_at,
        } => {
            let began = runner.begin_instruction(&binding_id, &instruction_id, pressed_at);
            state.on_instruction_result(began);
            if let Some(id) = state.instruction_key_holding() {
                runner.instruction_key_holds(&id);
            }
        }
        Effect::StartInstruction {
            binding_id,
            hotkey_string,
        } => from_rest::run(runner, state, reported, &binding_id, &hotkey_string),
        Effect::StartSecret {
            binding_id,
            hotkey_string,
        } => {
            let secret = DictationPhase::Recording {
                locked: false,
                shown: false,
            };
            if !claim_start(runner, reported, secret) {
                // Nothing shows yet: a tap goes to the app in front as if
                // DanyWhere weren't there; only a hold is told.
                state.on_start_result(&binding_id, false);
                state.secret_held = Some(binding_id);
                return;
            }
            let started = runner.start_secret(&binding_id, &hotkey_string);
            state.on_start_result(&binding_id, started);
        }
        Effect::PressKeys { keys } => runner.press_keys(keys),
        Effect::TellStartHeld { binding_id } => runner.start_held(&binding_id),
        Effect::Reveal { binding_id } => {
            announce(runner, reported, DictationPhase::Starting);
            // A press reported as a hold holds nothing back.
            runner.hold_back_server_audio(false);
            let revealed = runner.reveal(&binding_id);
            state.on_start_result(&binding_id, revealed);
            if revealed {
                runner.phase(RecordingPhase::Started);
            }
        }
        Effect::DiscardSecret { binding_id } => runner.discard_secret(&binding_id),
        Effect::Cancel(cancelling) => {
            runner.cancel(&cancelling);
            // A cancel while transcribing ends the take too.
            if cancelling.told() {
                runner.phase(RecordingPhase::Cancelled);
            }
            // DanyWhere: a recording dropped before its stop; a stopped
            // one is the dictation's.
            if cancelling.recording {
                runner.recording_cancelled();
            }
        }
    }
}
