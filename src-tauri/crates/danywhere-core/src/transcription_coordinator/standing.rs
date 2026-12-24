//! Which circle without a recording each workflow is in (`workflow::states`).
//!
//! The run ([`super::follow`]) follows one workflow at a time, the one whose
//! keys apply. A circle without a recording applies until a box leads out of
//! it, also while another profile's keys apply, so the run keeps it here for
//! each workflow ([`Homes`]): profiles that follow the same workflow share
//! it, and a workflow changed in the settings begins at rest. It is where a
//! recording began, too, and where one leads back to that ends by no box:
//! cancelled, or its microphone didn't open.
//!
//! What applies is told after each change ([`Standing`],
//! [`super::EffectRunner::stands`]), so that the shortcuts registered follow
//! (`workflow::registration::registered_now`), with the keys down: one that
//! is down stays registered until it goes up, or its release would never
//! come (`workflow::registration::keep_held`).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::workflow::run::{step, Event, Position};
use crate::workflow::{CircleChange, Kept, REST};

/// Where each workflow is that isn't at rest, and the keys down.
#[derive(Debug, Clone, Default)]
pub struct Standing {
    /// The workflows in another circle without a recording than rest.
    circles: Vec<(Arc<Kept>, u32)>,
    /// The keys down of a workflow that has such circles, as they were
    /// reported.
    pub held: Vec<String>,
    /// Why the circle changed last.
    pub why: Option<CircleChange>,
}

impl PartialEq for Standing {
    fn eq(&self, other: &Self) -> bool {
        self.held == other.held
            && self.circles.len() == other.circles.len()
            && self
                .circles
                .iter()
                .zip(&other.circles)
                .all(|((a, at), (b, bt))| at == bt && same_workflow(a, b))
    }
}

impl Standing {
    /// The circle without a recording `kept`'s workflow is in, by the
    /// workflow, not by who made it: two profiles that follow one share it.
    pub fn circle_of(&self, kept: &Kept) -> u32 {
        self.circles
            .iter()
            .find(|(of, _)| of.made.workflow == kept.made.workflow)
            .map_or(REST, |(_, circle)| *circle)
    }

    /// For the tests of whoever reads it: `circle` of `kept`, with the keys
    /// `held` down.
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_circle(kept: Arc<Kept>, circle: u32, held: &[&str]) -> Self {
        Self {
            circles: vec![(kept, circle)],
            held: held.iter().map(|keys| keys.to_string()).collect(),
            why: None,
        }
    }
}

fn same_workflow(a: &Arc<Kept>, b: &Arc<Kept>) -> bool {
    Arc::ptr_eq(a, b) || a.made.workflow == b.made.workflow
}

/// The circle without a recording of each workflow, and the keys that were
/// down there.
#[derive(Debug, Clone, Default)]
pub(super) struct Homes {
    homes: Vec<(Arc<Kept>, Position)>,
    /// The workflow each layer had last: one no layer has any more is
    /// forgotten.
    layers: BTreeMap<String, Arc<Kept>>,
    why: Option<CircleChange>,
}

impl Homes {
    /// `kept` is the workflow of `layer` now. One no layer has any more
    /// goes with its circle.
    pub(super) fn follow(&mut self, layer: Option<&String>, kept: &Arc<Kept>) {
        let Some(layer) = layer else {
            return;
        };
        self.layers.insert(layer.clone(), kept.clone());
        let layers = &self.layers;
        self.homes
            .retain(|(of, _)| layers.values().any(|has| same_workflow(of, has)));
    }

    /// Where `kept`'s workflow is while no recording of it runs.
    pub(super) fn of(&self, kept: &Arc<Kept>) -> Position {
        self.homes
            .iter()
            .find(|(of, _)| same_workflow(of, kept))
            .map(|(_, position)| position.clone())
            .unwrap_or_default()
    }

    /// `kept`'s workflow is at `position` now, where no recording runs,
    /// because of `why`.
    pub(super) fn note(&mut self, kept: &Arc<Kept>, position: &Position, why: CircleChange) {
        if !kept.has_states() {
            return;
        }
        let before = self.of(kept);
        if before.circle != position.circle {
            self.why = Some(why);
        }
        self.homes.retain(|(of, _)| !same_workflow(of, kept));
        self.homes.push((kept.clone(), position.clone()));
    }

    /// `keys` went up: a circle that lasts only while they are down
    /// ("switch while held") is left also in a workflow whose keys don't
    /// apply now, or whose recording runs. `current` is the workflow whose
    /// position the run itself moves, where no recording runs.
    pub(super) fn released(&mut self, keys: &str, current: Option<&Arc<Kept>>, now_ms: u64) {
        for (kept, position) in &mut self.homes {
            if current.is_some_and(|current| same_workflow(current, kept)) {
                continue;
            }
            let ran = step(
                &kept.made.workflow,
                position,
                Event::Release(keys),
                now_ms.max(
                    position
                        .held
                        .iter()
                        .map(|held| held.since_ms)
                        .max()
                        .unwrap_or(0),
                ),
            );
            let switches = ran.refused.is_none()
                && kept.idle.contains(&ran.position.circle)
                && ran.taken.iter().all(|exit| exit.steps.is_empty());
            if switches {
                if position.circle != ran.position.circle {
                    self.why = Some(CircleChange::Switched);
                }
                *position = ran.position;
            } else {
                crate::workflow::run::note_edge(position, keys, false, now_ms);
            }
        }
    }

    pub(super) fn standing(&self, held: Vec<String>) -> Standing {
        Standing {
            circles: self
                .homes
                .iter()
                .filter(|(_, position)| position.circle != REST)
                .map(|(kept, position)| (kept.clone(), position.circle))
                .collect(),
            held,
            why: self.why,
        }
    }

    /// Whether a workflow with circles beside rest is known.
    pub(super) fn any(&self) -> bool {
        !self.homes.is_empty()
    }
}
