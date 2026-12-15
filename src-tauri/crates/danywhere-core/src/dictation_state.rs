//! The state a dictation keeps between the calls that make it up: the
//! recording session, what the last dictation was made with, the overlay's
//! look, the hold on the input source, the spoken instruction, the
//! instruction field's wait, the dictation whose text goes on the
//! clipboard, the keys sent after a text and when the live overlay's text
//! was complete. The app owns one
//! [`DictationState`] in its state and hands it (or one of its parts) to
//! the code that needs it; tests make their own, so they no longer share
//! it.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::collected_pill::CollectedPill;
use crate::delivery::RecordingHold;
use crate::dictation_flow::instruction::InstructionSlot;
use crate::dictation_key_inserts::ClipboardRequest;
use crate::field_dictation::FieldWait;
use crate::live_text_end::TextOnScreen;
use crate::overlay_look::SessionLook;
use crate::own_keys::OwnKeys;
use crate::profile_redo::LastDictation;

/// Counts the recording sessions, so a late step of an earlier session
/// (a paste, a hidden overlay) doesn't touch a newer one.
#[derive(Default)]
pub struct RecordingSessions(AtomicU64);

impl RecordingSessions {
    /// The current recording session.
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    /// A new recording session begins; its number.
    pub fn begin(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// The app's state of the dictation in progress (see the module).
#[derive(Default)]
pub struct DictationState {
    sessions: RecordingSessions,
    last_dictation: LastDictation,
    overlay_look: SessionLook,
    recording_hold: RecordingHold,
    instruction: InstructionSlot,
    field: FieldWait,
    clipboard_request: ClipboardRequest,
    collected_pill: CollectedPill,
    own_keys: OwnKeys,
    text_on_screen: TextOnScreen,
}

impl DictationState {
    /// The recording sessions.
    pub fn sessions(&self) -> &RecordingSessions {
        &self.sessions
    }

    /// What the last dictation was made with.
    pub fn last_dictation(&self) -> &LastDictation {
        &self.last_dictation
    }

    /// The look of the dictation the overlay shows.
    pub fn overlay_look(&self) -> &SessionLook {
        &self.overlay_look
    }

    /// The hold the running recording took on the input source.
    pub fn recording_hold(&self) -> &RecordingHold {
        &self.recording_hold
    }

    /// The spoken instruction waiting for its dictation's end.
    pub fn instruction(&self) -> &InstructionSlot {
        &self.instruction
    }

    /// The instruction field's wait.
    pub fn field(&self) -> &FieldWait {
        &self.field
    }

    /// The dictation whose text goes on the clipboard ("Copy Last
    /// Transcript", or an app in front that missed the shortcut).
    pub fn clipboard_request(&self) -> &ClipboardRequest {
        &self.clipboard_request
    }

    /// The collected context's number in the pill of the dictation the
    /// overlay shows.
    pub fn collected_pill(&self) -> &CollectedPill {
        &self.collected_pill
    }

    /// The keys DanyWhere sent after a dictation's text and hasn't heard
    /// back from yet, which no shortcut takes for the person's.
    pub fn own_keys(&self) -> &OwnKeys {
        &self.own_keys
    }

    /// When the live overlay's text was complete, so the overlay stays a
    /// moment for its last words (`live_text_end`).
    pub fn text_on_screen(&self) -> &TextOnScreen {
        &self.text_on_screen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_states_count_their_own_sessions() {
        let one = DictationState::default();
        let other = DictationState::default();
        let before = other.sessions().current();
        let begun = one.sessions().begin();
        assert_eq!(one.sessions().current(), begun);
        assert_eq!(
            other.sessions().current(),
            before,
            "the other state's session stays"
        );
    }
}
