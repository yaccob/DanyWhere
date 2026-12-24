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

    /// Of two keys let go of shortly after one another the first counts
    /// first: the release that waits out its grace is carried out before the
    /// one `input` is, of another key. Where the recording ended by it, that
    /// effect; `input`'s key is up then too.
    pub(super) fn first_let_go(&mut self, input: &InputEvent, now: Instant) -> Option<Effect> {
        let another_waits = self
            .pending_release
            .as_ref()
            .is_some_and(|pending| pending.binding_id != input.binding_id);
        let records = self.recording_binding().is_some();
        if input.is_pressed || input.external.is_some() || !records || !another_waits {
            return None;
        }
        let effect = self.on_grace_expired()?;
        self.follow_input(input, now);
        Some(effect)
    }

    /// Whether `input` is the release of a key that doesn't hold the
    /// recording, another one or the one that began it, pressed again, and the
    /// workflow's run ends the recording by it: it waits out its grace, as the
    /// release of the key that holds it does, since X11 repeats a held key as
    /// releases and presses. Its press within the grace was such a repeat's
    /// and takes the release back.
    pub(super) fn release_waits_to_end(&mut self, input: &InputEvent, now: Instant) -> bool {
        let holds = self.session_holds() && !self.is_locked();
        let decides_alone = self
            .recording_binding()
            .is_some_and(|recording| recording != input.binding_id || !holds);
        // The key an instruction came as has a grace of its own.
        let instructed = self
            .instruction
            .as_ref()
            .is_some_and(|press| press.via.as_deref() == Some(input.binding_id.as_str()));
        if !decides_alone || instructed || input.external.is_some() {
            return false;
        }
        if input.is_pressed {
            let waits = |pending: &PendingRelease| pending.binding_id == input.binding_id;
            return self
                .pending_release
                .take_if(|pending| waits(pending))
                .is_some();
        }
        if self.pending_release.is_some() || !self.follow.ends_going_up(&input.hotkey_string, now) {
            return false;
        }
        self.pending_release = Some(PendingRelease {
            hold_threshold: input.hold_threshold,
            binding_id: input.binding_id.clone(),
            hotkey_string: input.hotkey_string.clone(),
            deadline: now + RELEASE_GRACE,
            released_at: now,
            instruction_key_down: false,
        });
        true
    }

    /// Ends the recording that runs, whichever key began it, where the
    /// workflow's run decided so as `keys` went up.
    pub(super) fn end_let_go(&mut self, keys: &str) -> Option<Effect> {
        let binding_id = self.recording_binding()?.to_string();
        let end = self.follow.ruled_end().flatten()?;
        self.let_pending_release_go();
        Some(self.begin_processing_with(binding_id, keys.to_string(), end))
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
