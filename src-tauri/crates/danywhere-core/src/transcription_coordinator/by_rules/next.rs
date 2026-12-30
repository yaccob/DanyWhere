//! The next dictation right after one. The release that ends a recording waits
//! for a bounce ([`GRACE_MS`]), and the next key may go down meanwhile: the
//! order in which the fingers did it counts (`bounce` in `workflow-rules.json`).
//! That such a key is heard at all is the work of
//! `workflow::registration::by_state`.

use super::*;
use crate::workflow::keys::same_key;

impl ByRules {
    /// The press of `keys` comes after the end of the recording, whose key went
    /// up a moment ago, if it does something where that leads: then that release
    /// counts, and the press after it. A key that does nothing there leaves the
    /// release waiting, and so does one that was down before.
    pub(super) fn follows_the_end(&mut self, keys: &str, effects: &mut Vec<Effect>) {
        if !self.records() || self.reports.going_up().is_empty() {
            return;
        }
        // What was due before the press comes before it.
        self.keys(effects);
        if self.does_something_after_the_end(keys) {
            self.reports.they_went_up();
        }
    }

    fn does_something_after_the_end(&self, keys: &str) -> bool {
        let Some(ready) = self.ready.as_ref().filter(|_| self.records()) else {
            return false;
        };
        if self.reports.down().iter().any(|down| same_key(down, keys)) {
            return false;
        }
        let evaluator = &ready.evaluator;
        let went_up = self.reports.going_up().into_iter();
        let after = went_up.fold(self.place.clone(), |after, up| evaluator.let_go(&after, up));
        ready.idle.contains(&after.state)
            && evaluator.pressed_exit(&after, keys, |_| false).is_some()
    }
}
