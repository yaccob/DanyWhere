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
//! It is so whether the workflow draws that start secret or, changed on
//! another system or with another library, open ([`super::follow`]). Only an
//! open one without a box that drops a short press runs on after a tap: it
//! shows then, locked. A key whose release after the hold time is drawn as
//! no hold shortcut's end starts all the same
//! ([`super::follow::Follow::own_press`]); where nothing is drawn for its
//! release at all, its recording locks once it is a hold.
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
        mut input: InputEvent,
        phase: TapThroughPhase,
        now: Instant,
    ) -> Option<Effect> {
        if let Some(binding_id) = self.held_key_binding(&input) {
            input.binding_id = binding_id;
        }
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
                    self.last_press = Some(now);
                    self.follow.press_held_back(&input.hotkey_string, now);
                    // A key whose release is drawn as no hold shortcut's end
                    // drives its recording as its box's circle goes on.
                    let Some(press) = self.follow.own_press().or_else(|| input.press()) else {
                        debug!(
                            "Ignoring press for '{}': its combination is in no list now",
                            input.binding_id
                        );
                        return None;
                    };
                    // Whether it starts is the workflow's run's.
                    let binding_id = self.follow.starts(true, &input.binding_id)?;
                    Some(self.begin_secretly(binding_id, input.hotkey_string, now, press))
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
                        self.follow.held(now);
                        // Whether its hold time shows it is the run's.
                        if !self.follow.reveals() {
                            if let Some(hold) = self.hold.as_mut() {
                                hold.held_unseen = true;
                            }
                            return None;
                        }
                        if let Some(hold) = self.hold.as_mut() {
                            hold.secret = false;
                            // Whatever its release would do, it is drawn
                            // to do nothing.
                            hold.locked = hold.press.mode == PressMode::Tap;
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
                // The key went up, whatever the coordinator makes of it.
                self.follow.release(&input.hotkey_string, now);
                match &self.stage {
                    Stage::Recording(id) if own(id) && self.is_secret() => {
                        if self.follow.runs_on_tapped(&input.hotkey_string) {
                            return Some(self.shows_from_here(input.binding_id));
                        }
                        self.stage = Stage::Idle;
                        self.hold = None;
                        self.let_pending_release_go();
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
            TapThroughPhase::Released => {
                let released = input.binding_id.clone();
                let effect = self.released(input, now);
                // Held on purpose without a box that shows it, and none for
                // its release where another profile applies since: it runs on.
                let runs_on = effect.is_none()
                    && self.pending_release.is_none()
                    && self.is_secret()
                    && self.recording_binding() == Some(released.as_str());
                if runs_on {
                    return Some(self.shows_from_here(released));
                }
                effect
            }
        }
    }

    /// [`TapThroughPhase::Released`]: the library decided it was a hold. It
    /// ends now, with the hold shortcut's values, without waiting out a grace
    /// window for repeats that a held-back key doesn't have.
    fn released(&mut self, input: InputEvent, now: Instant) -> Option<Effect> {
        match &self.stage {
            Stage::Recording(id)
                if *id == input.binding_id && self.session_holds() && !self.is_locked() =>
            {
                self.follow.release(&input.hotkey_string, now);
                if let Some(effect) = self.release_as_ruled(&input.binding_id, &input.hotkey_string)
                {
                    return effect;
                }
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
        }
    }

    /// The key of the secret recording `binding_id` is up and the recording
    /// runs on: no microphone stays open unseen.
    fn shows_from_here(&mut self, binding_id: String) -> Effect {
        if let Some(hold) = self.hold.as_mut() {
            hold.secret = false;
            hold.locked = true;
        }
        Effect::Reveal { binding_id }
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
            keys: hotkey_string.clone(),
            tap_through: true,
            own_threshold: None,
            held_unseen: false,
        });
        Effect::StartSecret {
            binding_id,
            hotkey_string,
        }
    }

    /// DanyWhere: the binding of the recording, where `input` is an edge of
    /// the key that holds it under another binding: the application in
    /// front changed the profile while the key was down, and the new
    /// profile registers that key under its own binding (A239, 4). Told
    /// by its combination as one press, the rule `end_keys::followed`
    /// follows a held key by (`key_sides::same_press`); a locked
    /// recording is held by no key. Within one profile two bindings are
    /// never the same press, since only one of them is registered.
    pub(super) fn held_key_binding(&self, input: &InputEvent) -> Option<String> {
        if input.external.is_some() {
            return None;
        }
        let (Stage::Recording(id) | Stage::Instruction(id)) = &self.stage else {
            return None;
        };
        let hold = self.hold.as_ref().filter(|hold| !hold.locked)?;
        (*id != input.binding_id
            && !hold.keys.is_empty()
            && crate::key_sides::same_press(&hold.keys, &input.hotkey_string))
        .then(|| id.clone())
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
