//! "Insert" while a recording runs in a circle no key leads out of with its
//! text (`workflow::without_end`): the workflow runs as it is drawn, and the
//! overlay and the tray's menu offer to end the recording, its text put in as
//! it was spoken ([`EndChoice::AsSpoken`]).
//!
//! What counts is the circle the recording stands in at each moment: the
//! offer comes and goes with a key, with a hold time that passes and with the
//! workflow of another profile whose keys apply, also before a key moves
//! there. It is worked out after each step of the coordinator, and before a
//! start, a reveal and an end are carried out, so that whoever shows the
//! recording knows it by then ([`EffectRunner::insert_offered`]).
//!
//! Each offer has a number, which a click names, so that a second click, or
//! one that comes after the recording ended otherwise, ends nothing: neither
//! this recording twice nor the next one.
//!
//! A recording that doesn't show offers nothing: its key may be one typed.
//! Only once that key is held past its hold time and its box for showing it
//! is gone, the person holds it on purpose.

use super::*;
use crate::workflow::Kept;

/// What the coordinator knows of its offer.
#[derive(Clone, Default)]
pub(super) struct Offering {
    /// The number of the offer that stands.
    pub(super) stands: Option<u32>,
    /// The number of the last one.
    last: u32,
    /// When a hold time passes in the recording's circle, so that it stands
    /// in another one though no key moves.
    pub(super) look_again: Option<Instant>,
    /// The workflow whose keys apply since no key moved: the run follows it
    /// at the next key's edge.
    ahead: Option<(Option<std::sync::Arc<Kept>>, Option<String>, Instant)>,
}

impl Offering {
    /// After a panic: nothing stands, and no number comes twice.
    pub(super) fn after(self) -> Self {
        Self {
            last: self.last,
            ..Self::default()
        }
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

    /// Another workflow's keys apply from `at` on, and no key moved; also
    /// where a press starts now that waited for the work on the text before,
    /// and the run is back in the workflow it was made in.
    pub(super) fn applies_ahead(
        &mut self,
        workflow: Option<std::sync::Arc<Kept>>,
        layer: Option<String>,
        at: Instant,
    ) {
        self.offering.ahead = Some((workflow, layer, at));
    }

    /// The run follows the workflow whose keys apply.
    pub(super) fn follows_now(&mut self) {
        self.offering.ahead = None;
    }

    /// Works out whether "Insert" is offered at `now`: a recording runs that
    /// shows, and no key ends it with its text from where it is.
    pub(super) fn look_at_offer(&mut self, now: Instant, keys_heard: bool) {
        self.offering.look_again = None;
        let on_purpose = self
            .hold
            .as_ref()
            .is_some_and(|hold| !hold.secret || hold.held_unseen);
        if self.recording_binding().is_none() || !on_purpose {
            self.offering.stands = None;
            if self.recording_binding().is_none() {
                self.offering.ahead = None;
            }
            return;
        }
        let held = self.key_holds();
        let mut ahead = None;
        let follow = match &self.offering.ahead {
            Some((workflow, layer, at)) => {
                let follow = ahead.insert(self.follow.clone());
                crate::tapped_key_log::without_lines(|| {
                    follow.offer_in(workflow.clone(), layer.clone(), Some(*at));
                });
                follow
            }
            None => &mut self.follow,
        };
        let has_end = follow.ends_by_a_key(now, held, keys_heard);
        let look_again = follow.hold_time_in_a_recording(now);
        self.offering.look_again = look_again;
        if has_end {
            self.offering.stands = None;
        } else if self.offering.stands.is_none() {
            self.offering.last = self.offering.last.wrapping_add(1);
            self.offering.stands = Some(self.offering.last);
        }
    }

    /// "Insert" was asked for, of the offer `turn`: ends the recording with
    /// its text as it was spoken, where that offer still stands.
    pub(super) fn on_insert_recording(&mut self, turn: u32) -> Option<Effect> {
        if self.offering.stands != Some(turn) {
            debug!("Insert came after its offer ended; the recording stays as it is");
            return None;
        }
        self.on_finish_as(Some(EndChoice::AsSpoken))
    }
}

/// Tells the runner what is offered, where that changed. `before`: a start,
/// a reveal or an end is about to be carried out.
pub(super) fn publish_offer(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    before: bool,
) {
    let keys_heard = state.recording_binding().is_none() || runner.keys_are_heard();
    state.look_at_offer(reported.beside.now(), keys_heard);
    let stands = state.offering.stands;
    if stands == reported.offer {
        return;
    }
    let withdrawn = reported.offer.take();
    reported.offer = stands;
    // One recording's offer never goes over into the next one's.
    if withdrawn.is_some() && stands.is_some() {
        runner.insert_offered(None, "", true);
    }
    let binding_id = state.recording_binding().unwrap_or_default();
    runner.insert_offered(stands, binding_id, before);
}

impl TranscriptionCoordinator {
    /// DanyWhere: "Insert" on the overlay or in the tray's menu, of the offer
    /// `turn` ([`EffectRunner::insert_offered`]): the recording ends and its
    /// text goes in as it was spoken; nothing where that offer is over.
    pub fn insert_recording(&self, turn: u32) {
        if self.tx.send(Command::InsertRecording { turn }).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }
}
