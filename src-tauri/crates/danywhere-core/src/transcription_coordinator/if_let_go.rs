//! The end the key that holds the recording would make if it were let go
//! of now, for what shows while the recording runs: the pill names the
//! profile the dictation would end with (`overlay_follow`), and that
//! profile follows this end (`app_profiles::shown_if_it_ended_now`), as
//! the real end's does (`app_profiles::settle_at_end`).
//!
//! There is no rule of its own here: the thread leaves a copy of its state
//! on the board after each step while a key holds the recording
//! ([`PhaseBoard::keep_held`]), and the question lets go of that key in a
//! copy of it, through the very steps its release takes ([`handle_step`]):
//! the workflow of the profile whose keys apply now offered to the run,
//! then the release, its grace run out. So a workflow changed on the page
//! "Workflow" counts as it does at the end, and where the run doesn't rule
//! the coordinator's own rules do. Nothing is carried out, and what the
//! copy logs below Warn is dropped.

use super::*;
use crate::workflow::{Followed, Kept};

/// The keys that apply now, as a key's edge hands them to the coordinator
/// ([`EffectRunner::workflow`], [`EffectRunner::workflow_layer`]).
#[derive(Debug, Clone, Default)]
pub struct KeysNow {
    /// The workflow of the profile whose keys apply.
    pub workflow: Option<std::sync::Arc<Kept>>,
    /// The layer it is of.
    pub layer: Option<String>,
    /// The hold time a release's edge carries.
    pub hold_threshold: Duration,
}

/// The coordinator's state after its last step, while a key holds the
/// recording; empty otherwise.
#[derive(Clone, Default)]
pub(super) struct HeldState(Option<Held>);

/// Of whichever run decides.
#[derive(Clone)]
enum Held {
    Coordinator(Box<CoordinatorState>),
    Rules(Box<super::by_rules::ByRules>),
}

impl std::fmt::Debug for HeldState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("HeldState").field(&self.0.is_some()).finish()
    }
}

impl PhaseBoard {
    /// Keeps `state` for [`PhaseBoard::end_if_let_go`] where a key holds
    /// its recording. Only the coordinator's thread calls it, after each
    /// step.
    pub(super) fn keep_held(&self, state: &CoordinatorState) {
        let held = || Held::Coordinator(Box::new(state.clone()));
        self.published().held = HeldState(state.key_holds().then(held));
    }

    /// [`Self::keep_held`] of the run by the workflow's rules.
    pub(super) fn keep_rules(&self, rules: &super::by_rules::ByRules) {
        let held = || Held::Rules(Box::new(rules.clone()));
        self.published().held = HeldState(rules.key_holds().then(held));
    }

    /// The end the key that holds the recording would make if it were let
    /// go of at `at`, with the exit it would take, as the dictation's end gets
    /// them ([`Effect::Stop`]); `None` where no key holds it, or where
    /// its release would end nothing (a tap, which locks the recording, or
    /// a workflow in which it goes on). `keys_now` is asked only where a
    /// key holds it.
    pub fn end_if_let_go(
        &self,
        keys_now: impl FnOnce() -> KeysNow,
        at: Instant,
    ) -> Option<(EndChoice, Option<(Followed, String)>)> {
        let state = self.published().held.0.clone()?;
        let keys = keys_now();
        crate::tapped_key_log::without_lines(|| match state {
            Held::Coordinator(state) => state.end_if_let_go(keys, at).map(|end| (end, None)),
            Held::Rules(rules) => {
                rules.end_if_let_go(keys.workflow.as_ref(), keys.layer.as_deref(), at)
            }
        })
    }
}

impl CoordinatorState {
    /// Whether a key holds the recording: its start or hold shortcut's
    /// press, not locked, or the instruction key's that cut it, not tapped.
    /// Not one still secret, whose release would be a tap.
    pub(super) fn key_holds(&self) -> bool {
        self.recording_binding().is_some()
            && !self.is_secret()
            && (self.instruction_key_down() || (self.session_holds() && !self.is_locked()))
    }

    /// [`PhaseBoard::end_if_let_go`] of this state, which goes with it: a
    /// release at `at` as [`handle_step`] takes it, and its grace run out.
    pub(super) fn end_if_let_go(mut self, keys: KeysNow, at: Instant) -> Option<EndChoice> {
        let instruction_id = self.instruction.as_ref().map(|press| {
            keys.workflow
                .as_ref()
                .and_then(|kept| instruction_under(kept, &press.key))
                .unwrap_or_else(|| press.id.clone())
        });
        self.follow.offer_in(keys.workflow, keys.layer, Some(at));
        let mut effect = self.let_go_of_its_key(instruction_id, keys.hold_threshold, at);
        while effect.is_none() && self.grace_deadline().is_some() {
            effect = self.on_grace_expired();
        }
        match effect {
            Some(Effect::Stop { end, .. }) => Some(self.follow.in_the_dictations_ids(end)),
            _ => None,
        }
    }

    /// The release of the key that holds the recording, by the way its
    /// edge comes; one that waits out its grace already comes no more.
    fn let_go_of_its_key(
        &mut self,
        instruction_id: Option<String>,
        hold_threshold: Duration,
        at: Instant,
    ) -> Option<Effect> {
        let release = |binding_id: String, hotkey_string: String| InputEvent {
            binding_id,
            hotkey_string,
            is_pressed: false,
            hold_threshold,
            external: None,
            received_at: at,
            roles: Roles::default(),
        };
        if let (true, Some(press)) = (self.instruction_key_down(), self.instruction.clone()) {
            return match press.via {
                None => {
                    self.on_instruction_key(&instruction_id?, &press.key, false, at, hold_threshold)
                }
                Some(_) if press.released_at.is_some() => None,
                Some(via) => self.on_input(release(via, press.key), at),
            };
        }
        if self.pending_release.is_some() {
            return None;
        }
        let binding_id = self.recording_binding()?.to_string();
        let hold = self.hold.as_ref()?;
        let tap_through = hold.tap_through;
        let release = release(binding_id, hold.keys.clone());
        if tap_through {
            self.on_tap_through(release, TapThroughPhase::Released, at)
        } else {
            self.on_input(release, at)
        }
    }
}

/// The id of the instruction key the release of `key` comes under where
/// `kept`'s keys are registered during the recording, with a hold
/// shortcut's modifiers too; `None` where none is on it.
fn instruction_under(kept: &Kept, key: &str) -> Option<String> {
    let (_, platform, library) = kept.made_with?;
    crate::workflow::registration::recording_bindings_of(
        &kept.values,
        &kept.made,
        platform,
        library,
    )
    .into_iter()
    .filter(|binding| crate::key_sides::same_press(&binding.current_binding, key))
    .find_map(|binding| crate::instruction_keys::instruction_id_of(&binding.id).map(str::to_string))
}

#[cfg(test)]
#[path = "if_let_go_tests.rs"]
pub(super) mod tests;
