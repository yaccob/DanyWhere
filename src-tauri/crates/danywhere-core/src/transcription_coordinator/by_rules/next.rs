//! The next dictation right after one. The release that ends a recording waits
//! for a bounce ([`GRACE_MS`]), and the next key may go down meanwhile: the
//! order in which the fingers did it counts (`bounce` in `workflow-rules.json`).
//! That such a key is heard at all is the work of
//! `workflow::registration::by_state`.

use super::*;
use crate::workflow::keys::same_key;

impl ByRules {
    /// The press of `keys` comes after the end of the recording, whose key went
    /// up a moment ago, if it does nothing in the recording but something where
    /// that release leads, in the workflow whose keys apply then: that release
    /// counts, and the press after it. A key that does something in the
    /// recording does that, as while the other one is down; one that does
    /// nothing in either leaves the release waiting, and so does one that was
    /// down before.
    pub(super) fn follows_the_end(&mut self, keys: &str, effects: &mut Vec<Effect>) {
        if !self.records() || !self.reports.is_going_up() {
            return;
        }
        // What was due before the press comes before it.
        self.keys(effects);
        let is_down = self.reports.down().iter().any(|down| same_key(down, keys));
        if !self.records() || is_down || self.does_something(keys) {
            return;
        }
        let after = self.once_they_went_up();
        if let Some((after, ended)) = after.filter(|(after, _)| after.does_something(keys)) {
            *self = after;
            effects.extend(ended);
        }
    }

    /// The run once the releases that only wait for a bounce counted, and what
    /// comes of them, where they end the recording.
    pub(super) fn once_they_went_up(&self) -> Option<(Self, Vec<Effect>)> {
        if !self.records() || !self.reports.is_going_up() {
            return None;
        }
        let (mut after, mut ended) = (self.clone(), Vec::new());
        after.reports.they_went_up();
        after.keys(&mut ended);
        after.applies(None);
        (!after.records()).then_some((after, ended))
    }

    /// Whether a press of `keys` does something where the run is.
    fn does_something(&self, keys: &str) -> bool {
        let press = Happening::Press(keys.to_string());
        let left_out = |exit: Trigger| self.leaves_out(exit);
        self.ready.as_ref().is_some_and(|ready| {
            // No hold time passes: the key it is of went up before.
            let answer = ready
                .evaluator
                .step_without(&self.place, &press, 0, left_out);
            !answer.does_nothing_at(&self.place)
        })
    }
}
