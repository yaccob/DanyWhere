//! A press remembered while a dictation is at work, for the run: where it
//! was made, what it means there, and the dictation it begins once that work
//! is done, which may be of another profile by then.

use std::sync::Arc;
use std::time::Duration;

use super::super::standing::same_workflow;
use super::{mode_of, Follow};
use crate::end_keys::EndChoice;
use crate::workflow::run::Event;
use crate::workflow::{Action, Exit, Kept, On, Workflow};

/// Where a press was made that is remembered while a dictation is at work:
/// the profile whose keys apply may be another one when that is done.
#[derive(Debug, Clone)]
pub(super) struct RememberedIn {
    pub(super) kept: Arc<Kept>,
    pub(super) layer: Option<String>,
    /// The circle without a recording it was made in.
    pub(super) circle: u32,
    pub(super) keys: String,
}

/// The box `keys` take by `on` in `circle`.
fn box_of<'w>(workflow: &'w Workflow, circle: u32, on: On, keys: &str) -> Option<&'w Exit> {
    workflow.exits_from(circle).find(|exit| {
        let named = exit.keys.as_deref();
        exit.on == on && named.is_some_and(|named| crate::key_sides::identical_press(named, keys))
    })
}

impl Follow {
    /// A press of `keys` is remembered from now on, or none (any more).
    pub(super) fn remembers(&mut self, keys: Option<&str>) {
        self.remembers = keys.is_some();
        self.remembered_in = match (keys, self.remembered_in.take()) {
            (Some(keys), Some(made)) if made.keys == keys => Some(made),
            (Some(keys), _) => self.kept.clone().map(|kept| RememberedIn {
                kept,
                layer: self.layer.clone(),
                circle: self.position.circle,
                keys: keys.to_string(),
            }),
            (None, _) => None,
        };
    }

    /// The dictation is done that a press waited for: the run goes back to
    /// the workflow and the circle it was made in, for the press means what
    /// is drawn there. Another profile's keys that apply now are followed
    /// with the next key, as after a change during a recording.
    pub(in super::super) fn back_where_remembered(&mut self) {
        let Some(made) = self.remembered_in.take() else {
            return;
        };
        let elsewhere = !self
            .kept
            .as_ref()
            .is_some_and(|kept| same_workflow(kept, &made.kept));
        if elsewhere {
            for held in self.homes.of(&made.kept).held {
                if !self.position.held.iter().any(|down| down.keys == held.keys) {
                    self.position.held.push(held);
                }
            }
            self.kept = Some(made.kept);
            self.layer = made.layer;
        }
        self.position.circle = made.circle;
    }

    /// The dictation a remembered press asked for begins now, in the profile
    /// whose keys apply, of the workflow `kept`: asked before
    /// [`Self::back_where_remembered`].
    pub(in super::super) fn dictates_in(&mut self, kept: Option<Arc<Kept>>) {
        let made = self.remembered_in.as_ref().map(|made| made.kept.clone());
        self.dictates_in = made
            .zip(kept)
            .filter(|(made, kept)| !Arc::ptr_eq(made, kept));
    }

    /// `end`, in the ids of the profile a remembered press was made in, in
    /// those of the profile its dictation began in, as the app looks it up
    /// there: by its key, never by an id another key has. As it is where the
    /// two are one, or no end there is on its key.
    pub(in super::super) fn in_the_dictations_ids(&self, end: EndChoice) -> EndChoice {
        let Some((made, dictation)) = &self.dictates_in else {
            return end;
        };
        crate::end_keys::as_begun(&dictation.values, &made.values, &end).unwrap_or(end)
    }

    /// How a press of `keys` drives the recording it starts out of the circle
    /// the run is in, where its box says it and no role does: that of the
    /// spoken instruction ([`super::super::CoordinatorState::instruction_press`]),
    /// and one no hold time says anything of ([`Self::hold_time_of`]), whose
    /// key counts as a hold key too once its release only leads on.
    pub(in super::super) fn drives_by_its_box(
        &self,
        keys: &str,
    ) -> Option<super::super::PressMode> {
        let kept = self.kept.as_ref()?;
        let workflow = &kept.made.workflow;
        let exit = box_of(workflow, self.position.circle, On::Press, keys)?;
        let instructs = exit.steps.first()?.action == Action::StartInstruction;
        let says_it = instructs || self.hold_time_of(keys) == Some(Duration::ZERO);
        says_it.then(|| mode_of(crate::workflow::drives(workflow, &kept.idle, exit)))
    }

    /// A press remembered while a dictation was at work, taken by the run
    /// now, in the circle it was pressed in; its key's release too, where it
    /// went up meanwhile.
    pub(in super::super) fn remembered(&mut self, pending: &super::super::PendingPress) {
        self.lost = false;
        self.outside = false;
        let (keys, at) = (&pending.hotkey_string, pending.pressed_at);
        if let Some(name) = pending.command {
            self.run(Event::Command(name), at);
            return;
        }
        let same =
            |held: &crate::workflow::run::Held| crate::key_sides::identical_press(&held.keys, keys);
        let down = self.position.held.iter().any(same);
        crate::workflow::run::forget_unheard_release(&mut self.position, keys, true);
        self.held_back = pending.tap_through && !pending.held;
        self.press(keys, at);
        self.held_back = false;
        if !down {
            self.release(keys, pending.released_at.unwrap_or(at));
        }
    }

    /// From how long on a press of `keys` in the circle the run is in is a
    /// hold there, by its workflow: a person may have set another hold time
    /// for it than the settings'. Zero where its release means the same
    /// however short it was; `None` where the press has no box.
    pub(in super::super) fn hold_time_of(&self, keys: &str) -> Option<Duration> {
        let workflow = &self.kept.as_ref()?.made.workflow;
        let pressed = box_of(workflow, self.position.circle, On::Press, keys)?;
        let passes = box_of(workflow, pressed.to, On::Time, keys);
        let ms = passes.map(|exit| workflow.hold_ms_of(exit));
        Some(Duration::from_millis(ms.unwrap_or_default()))
    }
}
