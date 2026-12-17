//! DanyWhere: a hold shortcut's tap-through press (user, 2026-12-06; sidecar
//! notes `2026-12-06_0545_haltetasten-loeschen-und-nachbearbeitung-je-taste`,
//! sections 5 and 6, and `2026-12-06_0715_auftrag-haltetaste-durchreichen`).
//!
//! A hold shortcut that is no start shortcut is registered so that its short
//! press reaches the app in front as if DanyWhere weren't there. The keyboard
//! library holds the key back and reports what the press turned out to be;
//! it alone decides between a tap and a hold, so nothing here measures the
//! press again:
//!
//! - [`TapThroughPhase::Pressed`]: the recording starts secretly, only the
//!   microphone runs ([`Effect::StartSecret`]);
//! - [`TapThroughPhase::Held`]: it shows ([`Effect::Reveal`]): overlay,
//!   sound, profile, selection, model;
//! - [`TapThroughPhase::Tapped`]: it is dropped without a trace
//!   ([`Effect::DiscardSecret`]), the key went to the app;
//! - [`TapThroughPhase::Released`]: the hold ends as a hold shortcut's does.
//!
//! While a recording shows, the app pauses tap-through (told by
//! [`EffectRunner::phase_changed`], [`PhaseChange::recording_shown`]): a press is then the shortcut's
//! at once (`Pressed` and `Held` together) and goes the way any press of a
//! start or hold shortcut goes during a recording.

use super::*;

/// What the keyboard library reported for a tap-through press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapThroughPhase {
    /// The key went down and is held back from the app.
    Pressed,
    /// Its hold time passed with the key down: the press is a hold.
    Held,
    /// A held press ended.
    Released,
    /// The press ended or was interrupted before its hold time: the key went
    /// to the app.
    Tapped,
}

impl CoordinatorState {
    /// A report on a tap-through press of `input.binding_id`.
    pub(super) fn on_tap_through(
        &mut self,
        input: InputEvent,
        phase: TapThroughPhase,
        now: Instant,
    ) -> Option<Effect> {
        let own = |id: &String| *id == input.binding_id;
        // A press an update's install held off: told at its hold, never
        // at its tap; whatever comes next forgets it.
        if let Some(held) = self.secret_held.take() {
            if held == input.binding_id && phase == TapThroughPhase::Held {
                return Some(Effect::TellStartHeld {
                    binding_id: input.binding_id,
                });
            }
        }
        match phase {
            TapThroughPhase::Pressed => match &self.stage {
                Stage::Idle => {
                    let Some(press) = input.press() else {
                        debug!(
                            "Ignoring press for '{}': its combination is in no list now",
                            input.binding_id
                        );
                        return None;
                    };
                    self.last_press = Some(now);
                    Some(self.begin_secretly(input.binding_id, input.hotkey_string, now, press))
                }
                Stage::Processing => {
                    let binding_id = input.binding_id.clone();
                    let effect = self.on_input(input, now);
                    if let Some(pending) = self
                        .pending_press
                        .as_mut()
                        .filter(|p| p.binding_id == binding_id)
                    {
                        pending.tap_through = true;
                    }
                    effect
                }
                // A recording shows: the app paused tap-through, so this
                // is a press as any other.
                Stage::Recording(_) | Stage::Instruction(_) => self.on_input(input, now),
            },
            TapThroughPhase::Held => {
                match &self.stage {
                    Stage::Recording(id) if own(id) && self.is_secret() => {
                        if let Some(hold) = self.hold.as_mut() {
                            hold.secret = false;
                        }
                        return Some(Effect::Reveal {
                            binding_id: input.binding_id,
                        });
                    }
                    Stage::Processing => {
                        if let Some(pending) = self
                            .pending_press
                            .as_mut()
                            .filter(|p| p.binding_id == input.binding_id && p.tap_through)
                        {
                            pending.held = true;
                        }
                    }
                    _ => {}
                }
                None
            }
            TapThroughPhase::Tapped => {
                match &self.stage {
                    Stage::Recording(id) if own(id) && self.is_secret() => {
                        self.stage = Stage::Idle;
                        self.hold = None;
                        self.pending_release = None;
                        return Some(Effect::DiscardSecret {
                            binding_id: input.binding_id,
                        });
                    }
                    Stage::Processing
                        if self
                            .pending_press
                            .as_ref()
                            .is_some_and(|p| p.binding_id == input.binding_id && p.tap_through) =>
                    {
                        debug!(
                            "Forgetting remembered press for '{}': it was a tap",
                            input.binding_id
                        );
                        self.pending_press = None;
                    }
                    _ => {}
                }
                None
            }
            TapThroughPhase::Released => match &self.stage {
                // The library decided it was a hold: it ends now, with the
                // hold shortcut's values, without waiting out a grace window
                // for repeats that a held-back key doesn't have.
                Stage::Recording(id) if own(id) && self.session_holds() && !self.is_locked() => {
                    let instruction_key_down = self.instruction_key_down();
                    self.finish_hold(
                        input.binding_id,
                        input.hotkey_string,
                        now,
                        Duration::ZERO,
                        instruction_key_down,
                    )
                }
                _ => self.on_input(input, now),
            },
        }
    }

    /// Start a secret recording for a tap-through press: only the
    /// microphone, until [`TapThroughPhase::Held`].
    pub(super) fn begin_secretly(
        &mut self,
        binding_id: String,
        hotkey_string: String,
        pressed_at: Instant,
        press: Press,
    ) -> Effect {
        self.stage = Stage::Recording(binding_id.clone());
        self.hold = Some(Hold {
            pressed_at,
            locked: false,
            press,
            secret: true,
        });
        Effect::StartSecret {
            binding_id,
            hotkey_string,
        }
    }

    /// Whether the running recording is still secret.
    pub(super) fn is_secret(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| hold.secret)
    }

    /// Whether a recording shows now: then tap-through is paused.
    #[cfg(test)]
    pub(super) fn tap_through_paused(&self) -> bool {
        self.phase().records_shown()
    }
}

#[cfg(test)]
#[path = "tap_through_tests.rs"]
mod tests;
