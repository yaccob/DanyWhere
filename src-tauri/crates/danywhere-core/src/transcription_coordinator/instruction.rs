//! The instruction key's part of the coordinator's state: the press that
//! cut a recording to its instruction, and its keys' edges until the
//! instruction is sent or locked.

use super::*;

/// DanyWhere: the instruction key's press that switched the recording to
/// its instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InstructionPress {
    /// The instruction key's id (`instruction_keys`).
    pub(super) id: String,
    /// Its combination as stored: what tells its release from another
    /// key's once a change of profile gave it another id (A239, 4).
    pub(super) key: String,
    pub(super) pressed_at: Instant,
    /// Tapped (released before `threshold`): an end shortcut sends the
    /// dictation; its next release means nothing.
    pub(super) locked: bool,
    /// The start or hold shortcut binding it came as, when it has exactly
    /// that one's combination (`start_keys::Roles::instruction`); `None`
    /// for its own binding (`instruction_key:<id>`).
    pub(super) via: Option<String>,
    /// Held at least this long, its release sends the dictation with the
    /// instruction key's values.
    pub(super) threshold: Duration,
    /// When `via`'s key went up, while that release waits out
    /// `RELEASE_GRACE` (X11 repeats a held key as release/press pairs,
    /// #1539; Linux reaches the instruction only this way, user,
    /// 2026-11-28): a press of `via` within it was a repeat and takes it
    /// back, else [`CoordinatorState::on_grace_expired`] resolves it.
    pub(super) released_at: Option<Instant>,
    /// Other instruction keys pressed during the instruction, as their own
    /// binding, and not let go of, as id and combination: their release
    /// means nothing.
    pub(super) others: Vec<(String, String)>,
}

/// DanyWhere: whether an instruction key's edge (`id`, `key`) is the key
/// (`other_id`, `other_key`): by its combination, as one press
/// (`key_sides::same_press`, the rule `end_keys::followed` follows a held
/// key into another profile by), since a change of profile gives the same
/// key another id and its layer may write it with its side (`ctrl+tab`
/// there, `control_left+tab` here); by its id only where a combination
/// isn't known. Two instruction keys of one profile are never one press.
fn same_instruction_key(id: &str, key: &str, other_id: &str, other_key: &str) -> bool {
    if key.trim().is_empty() || other_key.trim().is_empty() {
        return !id.is_empty() && id == other_id;
    }
    crate::key_sides::same_press(key, other_key)
}

impl CoordinatorState {
    /// DanyWhere: an edge of instruction key `instruction_id`, registered as
    /// its own binding (`instruction_key:<id>`, only during a recording).
    /// A press during a recording goes on to the instruction; once only,
    /// another press means nothing. Its release from `threshold` on sends
    /// the dictation with the instruction key's values; a shorter one locks
    /// the instruction until an end shortcut sends it. Nothing while idle
    /// or transcribing.
    pub(super) fn on_instruction_key(
        &mut self,
        instruction_id: &str,
        key: &str,
        is_pressed: bool,
        now: Instant,
        threshold: Duration,
    ) -> Option<Effect> {
        if let Some(effect) =
            self.instruction_key_as_any(instruction_id, key, is_pressed, threshold, now)
        {
            return effect;
        }
        let origin = crate::workflow::Origin::Instructs {
            id: instruction_id.to_string(),
        };
        self.follow.entry_key(&origin, key, is_pressed, now);
        if is_pressed {
            // The same key may end the recording in another circle.
            if let Some(Some(end)) = self.follow.ruled_end() {
                let binding_id = self.recording_binding()?.to_string();
                self.let_pending_release_go();
                return Some(self.begin_processing_with(
                    binding_id,
                    "instruction-key".to_string(),
                    end,
                ));
            }
            // Whether it cuts, and to which instruction, is the workflow's
            // run's ([`super::follow`]) where it rules.
            let cut_to = match self.follow.ruled_instruction() {
                Some(Some(id)) => id,
                Some(None) if matches!(self.stage, Stage::Recording(_)) => {
                    debug!("Instruction key '{instruction_id}' cuts nothing here");
                    return None;
                }
                _ => instruction_id.to_string(),
            };
            self.begin_instruction(&cut_to, key, None, now, threshold)
        } else {
            // An end drawn for its release is carried out also where the key
            // went down again after it cut.
            if let Some(Some(end)) = self.follow.ruled_end() {
                let binding_id = self.recording_binding()?.to_string();
                self.let_pending_release_go();
                return Some(self.begin_processing_with(
                    binding_id,
                    "instruction-key".to_string(),
                    end,
                ));
            }
            self.instruction_released(instruction_id, key, None, now)
        }
    }

    /// DanyWhere: an instruction key was pressed (as its own binding, or as
    /// start or hold shortcut binding `via`): from a recording of its text
    /// on to its instruction; nothing in any other stage.
    pub(super) fn begin_instruction(
        &mut self,
        instruction_id: &str,
        key: &str,
        via: Option<String>,
        now: Instant,
        threshold: Duration,
    ) -> Option<Effect> {
        let Stage::Recording(binding_id) = &self.stage else {
            debug!("Instruction key '{instruction_id}' ignored: no recording of a text");
            if let Some(press) = self.instruction.as_mut().filter(|_| via.is_none()) {
                press
                    .others
                    .push((instruction_id.to_string(), key.to_string()));
            }
            return None;
        };
        let binding_id = binding_id.clone();
        self.stage = Stage::Instruction(binding_id.clone());
        self.instruction = Some(InstructionPress {
            id: instruction_id.to_string(),
            key: key.to_string(),
            pressed_at: now,
            locked: false,
            via,
            threshold,
            released_at: None,
            others: Vec::new(),
        });
        Some(Effect::BeginInstruction {
            binding_id,
            instruction_id: instruction_id.to_string(),
            pressed_at: now,
        })
    }

    /// DanyWhere: the key that switched to the instruction (`via`, see
    /// [`InstructionPress::via`]) came up: held long enough, the dictation
    /// is sent with its values ([`EndChoice::Instruction`]); a tap locks
    /// the instruction. A release of another key, or after the lock, means
    /// nothing.
    pub(super) fn instruction_released(
        &mut self,
        instruction_id: &str,
        key: &str,
        via: Option<&str>,
        now: Instant,
    ) -> Option<Effect> {
        let Stage::Instruction(binding_id) = &self.stage else {
            return None;
        };
        let binding_id = binding_id.clone();
        let press = self
            .instruction
            .as_mut()
            .filter(|press| press.via.as_deref() == via)?;
        // DanyWhere: the key counts, not its id (A239, 4): the key that cut,
        // let go of after the application in front changed the profile,
        // comes as the instruction key of the same press there, under
        // another id; any other key's release means nothing, one pressed
        // during the instruction or one never seen going down.
        let cut_by_it = match via {
            Some(_) => press.id == instruction_id,
            None => same_instruction_key(&press.id, &press.key, instruction_id, key),
        };
        if !cut_by_it {
            if let Some(at) = press
                .others
                .iter()
                .position(|(id, other)| same_instruction_key(id, other, instruction_id, key))
            {
                press.others.remove(at);
            }
            return None;
        }
        if press.locked {
            return None;
        }
        let held = now.saturating_duration_since(press.pressed_at);
        // The workflow's run decides whether the release sends, and with
        // which end, where it rules ([`super::follow`]).
        let ruled = self.follow.ruled_end();
        let sends = match &ruled {
            Some(end) => end.is_some(),
            None => held >= press.threshold,
        };
        if !sends {
            debug!("Instruction key '{instruction_id}' tapped ({held:?}): an end shortcut sends");
            press.locked = true;
            return None;
        }
        // The end of the key that cut, in the profile it began in.
        let end = ruled
            .flatten()
            .unwrap_or_else(|| EndChoice::Instruction(press.id.clone()));
        // A key-up still in its grace window belongs to this recording.
        self.let_pending_release_go();
        Some(self.begin_processing_with(binding_id, "instruction-key".to_string(), end))
    }

    /// DanyWhere: whether the recording was cut for its instruction
    /// (`app_ports::dictation_flow::begin_instruction`). Not cut, it stays
    /// a recording of its text, as before the press.
    pub(super) fn on_instruction_result(&mut self, began: bool) {
        if began {
            return;
        }
        if let Stage::Instruction(binding_id) = &self.stage {
            debug!("The recording of '{binding_id}' was not cut; it records its text on");
            self.stage = Stage::Recording(binding_id.clone());
            self.instruction = None;
            self.follow.lose();
        }
    }

    /// DanyWhere: the id of the instruction key that cut the recording as
    /// its own binding, while the instruction runs and it isn't tapped:
    /// its release sends the dictation. `None` for one that came as a
    /// start or hold shortcut (`via`), whose key holds the recording
    /// already, and once a tap locked the instruction.
    pub(super) fn instruction_key_holding(&self) -> Option<String> {
        if !matches!(self.stage, Stage::Instruction(_)) {
            return None;
        }
        let press = self.instruction.as_ref()?;
        (press.via.is_none() && !press.locked).then(|| press.id.clone())
    }

    /// DanyWhere: an instruction key is down: it switched the recording to
    /// its instruction and has not come up since (not locked by a tap).
    pub(super) fn instruction_key_down(&self) -> bool {
        matches!(self.stage, Stage::Instruction(_))
            && self.instruction.as_ref().is_some_and(|press| !press.locked)
    }

    /// Deadline of the deferred release, if any — drives `recv_timeout`.
    /// DanyWhere: the earlier one of it and that of a start or hold
    /// shortcut's release that would end the instruction
    /// ([`InstructionPress::released_at`]).
    pub(super) fn grace_deadline(&self) -> Option<Instant> {
        let pending = self.pending_release.as_ref().map(|p| p.deadline);
        match (pending, self.instruction_release_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// DanyWhere: when the release of the start or hold shortcut binding the
    /// instruction key came as is resolved, while it waits out its grace.
    pub(super) fn instruction_release_deadline(&self) -> Option<Instant> {
        self.instruction
            .as_ref()
            .and_then(|press| press.released_at)
            .map(|released_at| released_at + RELEASE_GRACE)
    }

    /// DanyWhere: the waiting release of the start or hold shortcut binding
    /// the instruction key came as, resolved as that release
    /// ([`CoordinatorState::instruction_released`], measured to the key-up).
    pub(super) fn on_instruction_grace_expired(&mut self) -> Option<Effect> {
        let press = self.instruction.as_mut()?;
        let released_at = press.released_at.take()?;
        let id = press.id.clone();
        let key = press.key.clone();
        let via = press.via.clone();
        self.follow_waiting_release();
        self.instruction_released(&id, &key, via.as_deref(), released_at)
    }
}
