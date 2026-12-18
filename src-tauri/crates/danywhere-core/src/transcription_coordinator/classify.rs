//! What a key's edge is to a recording before the coordinator acts on it:
//! a release deferred by `RELEASE_GRACE` (X11's repeats) or a press that
//! takes such a release back, and what an input does while a dictation is
//! at work. Pure functions of the coordinator's state.

use super::{PressMode, Remembered};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PttAction {
    Passthrough,
    DeferRelease,
    CancelRelease,
}

/// What to do with an input that arrives while the pipeline is busy
/// (`Stage::Processing`). `remembered` is the press for the same binding
/// already waiting for the pipeline to drain, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BusyAction {
    /// Ignore the input entirely.
    Ignore,
    /// Remember the press; start recording when the pipeline finishes.
    Remember,
    /// This press cancels a previously remembered press: two presses during
    /// one busy window net to no-op, exactly as a press stops a locked
    /// session once recording.
    Forget,
}

pub(super) fn classify_busy_input(
    is_pressed: bool,
    mode: PressMode,
    remembered: Option<Remembered>,
) -> BusyAction {
    use PressMode::*;
    match (mode, is_pressed, remembered) {
        // Tap: presses alternate remember/forget to preserve parity.
        (Tap, true, Some(_)) => BusyAction::Forget,
        (Tap, true, None) => BusyAction::Remember,
        // A tap ignores releases.
        (Tap, false, _) => BusyAction::Ignore,
        // Hold modes: a press while busy means the user is holding the key —
        // start as soon as the pipeline drains. A press on a queued tap stops
        // it (parity); a press while the key is already down is a repeat.
        (Hold | Auto, true, None) => BusyAction::Remember,
        (Hold | Auto, true, Some(Remembered::Locked)) => BusyAction::Forget,
        (Hold | Auto, true, Some(Remembered::Held)) => BusyAction::Ignore,
        // Releases of a held pending press are deferred by the grace window
        // before reaching here and resolved by `finish_pending_hold`; any
        // other release (no press remembered, or already locked) is noise.
        (Hold | Auto, false, _) => BusyAction::Ignore,
    }
}

/// Decide whether a key-up should be deferred (so auto-repeat can cancel it)
/// or a key-down cancels a deferred release. `hold_to_talk` is whether a
/// release currently ends the session: true for an unlocked session that
/// holds, false for a tap and a locked session. `held_binding` is the
/// binding whose key we believe is down — the one recording, or the one
/// remembered while the pipeline is busy.
pub(super) fn classify_ptt_event(
    pending_release_binding: Option<&str>,
    is_pressed: bool,
    hold_to_talk: bool,
    binding_id: &str,
    held_binding: Option<&str>,
) -> PttAction {
    if !hold_to_talk {
        return PttAction::Passthrough;
    }

    if is_pressed {
        if pending_release_binding == Some(binding_id) {
            PttAction::CancelRelease
        } else {
            PttAction::Passthrough
        }
    } else if held_binding == Some(binding_id) && pending_release_binding.is_none() {
        PttAction::DeferRelease
    } else {
        PttAction::Passthrough
    }
}
