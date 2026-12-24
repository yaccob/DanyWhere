//! What the coordinator does in a workflow with circles between recordings
//! (`workflow::states`, [`super::standing`]): there every key goes through
//! the workflow's run, whatever the list it is registered for, since the
//! same key means something else in another circle.

use super::*;

impl CoordinatorState {
    /// The start the run decided in this step, begun for the key `keys`;
    /// nothing where it decided none.
    pub(super) fn start_as_ruled(
        &mut self,
        keys: &str,
        at: Instant,
        hold_threshold: Duration,
    ) -> Option<Effect> {
        self.follow.ruling()?;
        let press = self.follow.own_press();
        if let Some(binding_id) = self.follow.starts_instruction() {
            return Some(self.begin_instruction_from_rest(
                binding_id,
                keys.to_string(),
                at,
                press,
                hold_threshold,
            ));
        }
        let binding_id = self.follow.starts(false, "")?;
        let press = press.unwrap_or(Press {
            mode: PressMode::Auto,
            hold_id: None,
            by_key: true,
        });
        let locked = press.mode == PressMode::Tap;
        Some(self.begin_recording(
            binding_id,
            keys.to_string(),
            at,
            locked,
            press,
            hold_threshold,
        ))
    }

    /// The press remembered while a dictation was at work, taken now as the
    /// workflow has it in the circle it was pressed in, so that the
    /// recording it starts runs on through the workflow and leads where it
    /// is drawn.
    pub(super) fn start_remembered(&mut self, pending: PendingPress) -> Option<Effect> {
        debug!(
            "Pipeline drained; the remembered press for '{}' goes through the workflow",
            pending.binding_id
        );
        self.follow.remembered(&pending);
        let mode = if pending.locked {
            PressMode::Tap
        } else {
            pending.press.mode
        };
        let press = Press {
            mode,
            ..pending.press
        };
        let (keys, at) = (pending.hotkey_string, pending.pressed_at);
        if let Some(binding_id) = self.follow.starts_instruction() {
            return Some(self.begin_instruction_from_rest(
                binding_id,
                keys,
                at,
                Some(press),
                pending.hold_threshold,
            ));
        }
        if let Some(binding_id) = self.follow.starts(true, "") {
            return Some(self.begin_secretly(binding_id, keys, at, press));
        }
        let binding_id = self.follow.starts(false, "")?;
        let start = self.begin_recording(
            binding_id,
            keys,
            at,
            pending.locked,
            press,
            pending.hold_threshold,
        );
        if let Some(hold) = &mut self.hold {
            hold.tap_through = pending.tap_through;
        }
        Some(start)
    }

    /// The end the box of `keys` stands for, where its press comes under
    /// a binding of the box's own while the run doesn't rule: a key that
    /// ends a recording ends one the run doesn't follow too.
    pub(super) fn end_of_its_box(&self, binding_id: &str, keys: &str) -> Option<EndChoice> {
        let is_a_boxs = crate::workflow::decide::is_exit_binding(binding_id)
            || crate::end_keys::end_id_of(binding_id) == Some("");
        is_a_boxs.then(|| self.follow.any_end(keys)).flatten()
    }

    /// A hold time passed that a circle without a recording waits for.
    /// Its moment is when it passed, however late the thread wakes.
    pub(super) fn on_time_passed(&mut self) -> Option<Effect> {
        let now = self.follow.hold_time_due(self.stage == Stage::Processing)?;
        let keys = self.follow.key_due().unwrap_or_default();
        self.follow.time_passed(now);
        match self.stage {
            Stage::Idle => self.start_as_ruled(&keys, now, Duration::ZERO),
            _ => None,
        }
    }

    /// Back to rest, where no recording runs; a press remembered meanwhile
    /// meant something in the circle left, so it goes.
    pub(super) fn on_to_rest(&mut self) {
        if self.recording_binding().is_some() {
            debug!("A recording runs: the workflow stays where it is");
            return;
        }
        self.pending_press = None;
        self.follow.back_to_rest();
    }

    /// An edge of end shortcut `end_id`, which came as `key`, where the
    /// workflow has circles between recordings: a key as any other.
    pub(super) fn end_key_as_any(
        &mut self,
        end_id: &str,
        key: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) -> Option<Effect> {
        let binding_id = crate::end_keys::binding_id(end_id);
        let input = InputEvent {
            binding_id,
            hotkey_string: key.to_string(),
            is_pressed,
            hold_threshold,
            external: None,
            received_at: at,
            roles: Roles {
                end: (is_pressed && !end_id.is_empty()).then(|| end_id.to_string()),
                ..Roles::default()
            },
        };
        self.on_input(input, at)
    }

    /// An edge of an instruction shortcut that came as `key` where the
    /// workflow has circles between recordings and no recording is of a
    /// text: a key as any other. `None` where the instruction shortcut's
    /// own way takes it ([`CoordinatorState::on_instruction_key`]).
    pub(super) fn instruction_key_as_any(
        &mut self,
        instruction_id: &str,
        key: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) -> Option<Option<Effect>> {
        let records = self.recording_binding().is_some();
        if !self.follow.has_states() || key.is_empty() || records {
            return None;
        }
        let input = InputEvent {
            binding_id: crate::instruction_keys::binding_id(instruction_id),
            hotkey_string: key.to_string(),
            is_pressed,
            hold_threshold,
            external: None,
            received_at: at,
            roles: Roles::default(),
        };
        Some(self.on_input(input, at))
    }
}
