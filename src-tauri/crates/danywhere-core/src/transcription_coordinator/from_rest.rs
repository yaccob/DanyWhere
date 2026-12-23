//! A spoken instruction started at rest (a workflow's exit at rest whose
//! steps begin with A8): the recording is the instruction from its first
//! moment, and nothing is dictated before it. The coordinator records it
//! in [`Stage::Instruction`] without an instruction key's press
//! ([`CoordinatorState::instruction`] stays empty), so the instruction keys
//! do nothing during it (`begin_instruction` cuts only a recording of a
//! text), a press or release ends it as the workflow's run decides, as for
//! any recording, a command from outside ends it as a command ends any,
//! and Escape cancels it.

use super::*;

impl CoordinatorState {
    /// Starts the recording of `binding_id`, pressed as `hotkey_string` at
    /// `pressed_at`, as the spoken instruction; `press` is how its key
    /// drives it, by its roles (none where the binding is no start or hold
    /// shortcut's: then its release goes to the run, as an "Auto" press's
    /// does). Optimistic, as every start: rolled back by
    /// [`CoordinatorState::on_start_result`] where it doesn't begin.
    pub(super) fn begin_instruction_from_rest(
        &mut self,
        binding_id: String,
        hotkey_string: String,
        pressed_at: Instant,
        press: Option<Press>,
        hold_threshold: Duration,
    ) -> Effect {
        let press = press.unwrap_or(Press {
            mode: PressMode::Auto,
            hold_id: None,
            by_key: true,
        });
        // A tap never ends on a release: locked from the start.
        let locked = press.mode == PressMode::Tap;
        // Its bookkeeping is a start's; the effect is the instruction's.
        let _start = self.begin_recording(
            binding_id.clone(),
            hotkey_string.clone(),
            pressed_at,
            locked,
            press,
            hold_threshold,
        );
        self.stage = Stage::Instruction(binding_id.clone());
        self.instruction = None;
        Effect::StartInstruction {
            binding_id,
            hotkey_string,
        }
    }

    /// `press` of `binding_id` as its release counts: a key whose exit at
    /// rest starts the spoken instruction may send at its release as an
    /// instruction shortcut's does, an end no hold shortcut has
    /// (`workflow::roles`), so what the release does is the workflow's to
    /// say, and the press doesn't lock the recording.
    pub(super) fn instruction_press(&self, press: Press, binding_id: &str) -> Press {
        let tap = press.mode == PressMode::Tap && press.by_key;
        if tap && self.follow.instruction_binding(binding_id) {
            return Press {
                mode: PressMode::Auto,
                ..press
            };
        }
        press
    }

    /// The press of `pending`, remembered while a dictation was at work,
    /// starts the spoken instruction its exit at rest takes: locked where
    /// it was let go of meanwhile.
    pub(super) fn remembered_instruction(&mut self, pending: PendingPress) -> Effect {
        let press = Press {
            mode: if pending.locked {
                PressMode::Tap
            } else {
                pending.press.mode
            },
            ..pending.press
        };
        self.begin_instruction_from_rest(
            pending.binding_id,
            pending.hotkey_string,
            pending.pressed_at,
            Some(press),
            pending.hold_threshold,
        )
    }
}

/// Carries out [`Effect::StartInstruction`] as a start is carried out: the
/// phase claimed first (a start held for an update is refused and said),
/// the server's audio held back for a hold shortcut alone, then the start
/// and its result.
pub(super) fn run(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    binding_id: &str,
    hotkey_string: &str,
) {
    if !claim_start(runner, reported, DictationPhase::Starting) {
        runner.start_held(binding_id);
        state.on_start_result(binding_id, false);
        runner.phase(RecordingPhase::StartFailed);
        return;
    }
    runner.hold_back_server_audio(state.held_back.is_some());
    let started = runner.start_instruction(binding_id, hotkey_string);
    state.on_start_result(binding_id, started);
    runner.phase(if started {
        RecordingPhase::Started
    } else {
        RecordingPhase::StartFailed
    });
}
