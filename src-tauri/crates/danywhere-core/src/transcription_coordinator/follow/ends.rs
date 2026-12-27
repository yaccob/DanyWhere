//! Whether a key ends the recording with its text from where it is, for the
//! offer of "Insert" ([`super::super::insert_offer`]).

use std::time::{Duration, Instant};

use super::Follow;
use crate::append_text::KeyPlatform;
use crate::workflow::run::{next_due, step, Event};
use crate::workflow::without_end::WaysOut;

impl Follow {
    /// Whether a key ends the recording at `at` with its text, whatever comes
    /// before it. `held`: a key holds it whose release the coordinator ends it
    /// by itself where the run doesn't rule. Without any workflow (a runner
    /// that keeps none) the coordinator's own rules end it.
    pub(in super::super) fn ends_by_a_key(
        &mut self,
        at: Instant,
        held: bool,
        keys_heard: bool,
    ) -> bool {
        let now = self.ms(at);
        if let Some(kept) = &self.unrun {
            return held || !keys_heard || lists_end(kept);
        }
        let Some(kept) = &self.kept else {
            return true;
        };
        let ways = WaysOut::of(kept, keys_heard);
        if self.lost || !self.in_a_recording() {
            return held || ways.anywhere();
        }
        let ran = step(&kept.made.workflow, &self.position, Event::Tick, now);
        ways.by_a_key(&ran.position, now)
    }

    /// When the next hold time passes in the recording's circle after `at`;
    /// none where it waits for none.
    pub(in super::super) fn hold_time_in_a_recording(&mut self, at: Instant) -> Option<Instant> {
        let now = self.ms(at);
        let kept = self.kept.as_ref()?;
        if self.lost || !self.in_a_recording() {
            return None;
        }
        let ran = step(&kept.made.workflow, &self.position, Event::Tick, now);
        let due = next_due(&kept.made.workflow, &ran.position)?;
        Some(self.t0? + Duration::from_millis(due))
    }
}

/// Whether a key of the lists ends a recording where their workflow has an
/// error: an end shortcut registered during one
/// (`workflow::registration::list_bindings`), or a start or hold shortcut with
/// the combination of one.
fn lists_end(kept: &crate::workflow::Kept) -> bool {
    let values = &kept.values;
    let platform = kept
        .made_with
        .map_or_else(KeyPlatform::current, |(_, platform, _)| platform);
    let during = crate::workflow::registration::list_bindings(values, platform);
    let mut at_rest = values.start_keys.iter().map(|key| &key.shortcut);
    let mut holding = values.hold_keys.iter().map(|key| &key.shortcut);
    let is_end = |keys: &String| crate::end_keys::end_with_combination(values, keys).is_some();
    during
        .iter()
        .any(|binding| crate::end_keys::end_id_of(&binding.id).is_some())
        || at_rest.any(is_end)
        || holding.any(is_end)
}
