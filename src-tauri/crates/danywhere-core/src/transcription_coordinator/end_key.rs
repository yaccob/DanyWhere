//! An edge of an end shortcut, with the key it came as: its box in the
//! circle the recording is in says what it does. A person may draw boxes
//! for one end on several keys, and a box on the same key in another circle
//! that does something else.

use std::time::{Duration, Instant};

use log::{debug, warn};

use super::{Command, CoordinatorState, Effect, TranscriptionCoordinator};
use crate::end_keys::EndChoice;
use crate::key_sides::same_press;

impl TranscriptionCoordinator {
    /// DanyWhere: an end shortcut (`end_keys`) was pressed: ends the running
    /// recording with it; nothing without one.
    pub fn finish_with_end_key(&self, end_id: &str) {
        self.send_end_key(end_id, "", true, Duration::ZERO, Instant::now());
    }

    /// DanyWhere: an edge of end shortcut `end_id`, which came as the
    /// combination `key` at `at`: what the box of `key` says there
    /// (`CoordinatorState::on_end_key_edge`).
    pub fn send_end_key(
        &self,
        end_id: &str,
        key: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) {
        let command = Command::EndKey {
            end_id: end_id.to_string(),
            key: key.to_string(),
            is_pressed,
            hold_threshold,
            received_at: at,
        };
        if self.tx.send(command).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }
}

impl CoordinatorState {
    /// DanyWhere: an end shortcut (`end_keys`) was pressed: it ends the
    /// recording however it was started, held or locked, with that end.
    /// Nothing while idle or transcribing.
    #[cfg(test)]
    pub(super) fn on_end_key(&mut self, end_id: &str) -> Option<Effect> {
        self.on_end_key_as(end_id, "", Instant::now())
    }

    /// [`Self::on_end_key`] of the shortcut that came as `combo` at `at`.
    fn on_end_key_as(&mut self, end_id: &str, combo: &str, at: Instant) -> Option<Effect> {
        let origin = crate::workflow::Origin::Ends(EndChoice::Key(end_id.to_string()));
        self.follow.entry_key(&origin, combo, true, at);
        let binding_id = self.recording_binding()?.to_string();
        // DanyWhere: the end is the one the workflow's run decided
        // ([`super::follow`]), the shortcut's own where it doesn't rule.
        let end = match self.follow.ruled_end() {
            Some(Some(end)) => end,
            Some(None) => {
                debug!("End shortcut '{end_id}' ends nothing here");
                return None;
            }
            // The key of a box no end shortcut stands for.
            None if end_id.is_empty() => {
                self.follow.any_end(combo).unwrap_or(EndChoice::InsertOnly)
            }
            None => EndChoice::Key(end_id.to_string()),
        };
        // A key-up still in its grace window belongs to this recording.
        self.let_pending_release_go();
        Some(self.begin_processing_with(binding_id, "end-key".to_string(), end))
    }

    /// An edge of end shortcut `end_id`, which came as `key`: its press ends
    /// the recording, or goes on to the instruction where its box there
    /// says so, and only then its release means something. In a workflow with
    /// circles between recordings it is a key as any other ([`super::between`]).
    pub(super) fn on_end_key_edge(
        &mut self,
        end_id: &str,
        key: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) -> Option<Effect> {
        if self.follow.has_states() && !key.is_empty() {
            return self.end_key_as_any(end_id, key, is_pressed, hold_threshold, at);
        }
        if !is_pressed {
            let Some(instruction_id) = self.cut_to_with(key) else {
                self.follow.up_elsewhere(key, at);
                return None;
            };
            return self.on_instruction_key(&instruction_id, key, false, at, hold_threshold);
        }
        let ended = self.on_end_key_as(end_id, key, at);
        if ended.is_some() {
            return ended;
        }
        let instruction_id = self.follow.ruled_instruction().flatten()?;
        self.begin_instruction(&instruction_id, key, None, at, hold_threshold)
    }

    /// The instruction a press of `key`, which came as a shortcut's own,
    /// went on to in this recording.
    pub(super) fn cut_to_with(&self, key: &str) -> Option<String> {
        let press = self.instruction.as_ref()?;
        (press.via.is_none() && same_press(&press.key, key)).then(|| press.id.clone())
    }
}
