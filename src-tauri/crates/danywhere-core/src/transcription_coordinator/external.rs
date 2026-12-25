//! What comes from outside the keyboard: the commands
//! (`--toggle-transcription`, `--toggle-post-process` and their signals),
//! which do what the circle the dictation is in has for them
//! (`workflow::commands`), and DanyWhere's own field that dictates into
//! itself, whose button always ends what it started.

use super::*;
use crate::workflow::commands::{drawn_in, Command as Toggled, Phase};

/// Where a toggle that is no key comes from, with how it ends a recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum External {
    /// A command from outside: the circle decides.
    Command(Toggled),
    /// DanyWhere's own: it ends a recording in any circle.
    Own(EndChoice),
}

impl External {
    /// Whether it is a command that starts nothing at rest.
    pub(super) fn has_no_start(&self) -> bool {
        matches!(self, Self::Command(command) if command.binding_id.is_none())
    }
}

#[cfg(test)]
impl From<EndChoice> for External {
    fn from(end: EndChoice) -> Self {
        Self::Own(end)
    }
}

impl CoordinatorState {
    /// The end `from` gives the recording that runs; `None` where a command
    /// does nothing in the circle it is in. Where the run rules, its exit
    /// says the end; else the end the app read in the profile in use, said
    /// in the ids of the profile the recording began in. Where the run
    /// doesn't follow the recording, what runs says which circle it is.
    pub(super) fn end_from_outside(&self, from: External) -> Option<EndChoice> {
        let command = match from {
            External::Own(end) => return Some(self.follow.end_as_begun(end)),
            External::Command(command) => command,
        };
        let drawn = self.follow.command_drawn().unwrap_or_else(|| {
            let phase = match self.stage {
                Stage::Instruction(_) => Phase::Instruction,
                _ if self.is_secret() => Phase::Secret,
                _ => Phase::Text,
            };
            self.drawn_for(command.name, phase, !self.is_locked())
        });
        if !drawn {
            return None;
        }
        match self.follow.ruled_end() {
            // A box that only leads on in the recording ends nothing.
            Some(ruled) => ruled,
            None => command.end.map(|end| self.follow.end_as_begun(end)),
        }
    }

    /// Whether `input` is a command that does nothing while a dictation is
    /// at work: it starts nothing, so there is no start to remember, or it
    /// wouldn't end the dictation remembered already, so it doesn't take it
    /// back either.
    pub(super) fn command_does_nothing_at_work(&self, input: &InputEvent) -> bool {
        let Some(External::Command(command)) = &input.external else {
            return false;
        };
        match &self.pending_press {
            Some(pending) => {
                // One remembered by a command starts in the circle that one
                // leads to; a key's in one of its kind.
                let led_to = pending.command.and_then(|name| self.follow.leads_to(name));
                if let Some(circle) = led_to {
                    return !self.follow.has_box_for(circle, command.name);
                }
                let phase = if self.follow.instruction_binding(&pending.binding_id) {
                    Phase::Instruction
                } else {
                    Phase::Text
                };
                !self.drawn_for(command.name, phase, !pending.locked)
            }
            // With circles between recordings the run said what it starts
            // (`Follow::press_at_work`).
            None => command.binding_id.is_none() && !self.follow.has_states(),
        }
    }

    fn drawn_for(&self, name: &str, phase: Phase, held: bool) -> bool {
        self.follow
            .workflow()
            .is_none_or(|workflow| drawn_in(workflow, name, phase, held))
    }
}
