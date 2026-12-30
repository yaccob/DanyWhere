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
//! A circle that lasts only while a key is held is over with that key, also
//! where the key goes up while a recording runs: the box that ends the
//! recording leads into the circle, and what went up meanwhile leads on from
//! there ([`Homes::led_on`]).
//!
//! What applies is told after each change ([`Standing`],
//! [`super::EffectRunner::stands`]), so that the shortcuts registered follow
//! (`workflow::registration::registered_now`), with the keys down: one that
//! is down stays registered until it goes up, or its release would never
//! come (`workflow::registration::keep_held`). That holds for the keys of
//! every workflow that is known here, whichever profile's keys apply, and for
//! one pressed while a dictation is at work in every workflow, with such
//! circles or without.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::workflow::registration::by_state::KeysNow;
use crate::workflow::registration::At;
use crate::workflow::run::{let_go, step, Event, Held, Position};
use crate::workflow::{CircleChange, Kept, REST};

/// Where each workflow is that isn't at rest, and the keys down.
#[derive(Debug, Clone, Default)]
pub struct Standing {
    /// The workflows in another circle without a recording than rest.
    circles: Vec<(Arc<Kept>, u32)>,
    /// The keys down of a workflow that has such circles, and those pressed
    /// while a dictation was at work in any, as they were reported.
    pub held: Vec<String>,
    /// Why the circle changed last.
    pub why: Option<CircleChange>,
    /// What the state the run is in needs registered; only the run by the
    /// rules says it.
    keys: Option<KeysOf>,
}

/// What is registered while the run by the rules decides.
#[derive(Debug, Clone)]
pub struct KeysOf {
    /// The workflow it follows.
    pub kept: Arc<Kept>,
    pub now: KeysNow,
}

impl PartialEq for KeysOf {
    fn eq(&self, other: &Self) -> bool {
        self.now == other.now && same_workflow(&self.kept, &other.kept)
    }
}

impl PartialEq for Standing {
    fn eq(&self, other: &Self) -> bool {
        self.held == other.held
            && self.keys == other.keys
            && self.circles.len() == other.circles.len()
            && self
                .circles
                .iter()
                .zip(&other.circles)
                .all(|((a, at), (b, bt))| at == bt && same_workflow(a, b))
    }
}

impl Standing {
    /// The circles without a recording other than rest, and the keys down.
    pub(super) fn now(
        circles: Vec<(Arc<Kept>, u32)>,
        held: Vec<String>,
        why: Option<CircleChange>,
    ) -> Self {
        Self {
            circles,
            held,
            why,
            keys: None,
        }
    }

    pub(super) fn with_keys(self, keys: Option<KeysOf>) -> Self {
        Self { keys, ..self }
    }

    #[cfg(test)]
    pub(super) fn without_keys(self) -> Self {
        self.with_keys(None)
    }

    /// The same for the Secure Input fallback ([`KeysNow::in_fallback`]).
    pub fn in_fallback(mut self) -> Self {
        if let Some(keys) = self.keys.take() {
            let now = keys.now.in_fallback();
            self.keys = Some(KeysOf { now, ..keys });
        }
        self
    }

    /// What the state of the run by the rules needs registered.
    pub fn keys(&self) -> Option<&KeysNow> {
        self.keys.as_ref().map(|keys| &keys.now)
    }

    /// Whether [`Self::keys`] are those of `kept`'s workflow.
    pub fn keys_are_of(&self, kept: &Arc<Kept>) -> bool {
        let keys = self.keys.as_ref();
        keys.is_some_and(|keys| same_workflow(&keys.kept, kept))
    }

    /// Where `kept`'s workflow is, for whoever registers its keys: what the
    /// run by the rules needs, whichever workflow it follows, or the circle
    /// it is in.
    pub fn at(&self, kept: &Kept) -> At<'_> {
        match &self.keys {
            Some(keys) => At::State(&keys.now),
            None => At::Circle(self.circle_of(kept)),
        }
    }

    /// Whether every workflow is in the circle it is in by `other`.
    pub(super) fn same_circles(&self, other: &Self) -> bool {
        let without_keys = |of: &Self| Self {
            held: Vec::new(),
            keys: None,
            ..of.clone()
        };
        without_keys(self) == without_keys(other)
    }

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
        Self::in_circles(vec![(kept, circle)], held)
    }

    /// [`Self::in_circle`] for several workflows.
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_circles(circles: Vec<(Arc<Kept>, u32)>, held: &[&str]) -> Self {
        Self {
            circles,
            held: held.iter().map(|keys| keys.to_string()).collect(),
            why: None,
            keys: None,
        }
    }
}

pub(super) fn same_workflow(a: &Arc<Kept>, b: &Arc<Kept>) -> bool {
    Arc::ptr_eq(a, b) || a.made.workflow == b.made.workflow
}

/// The circle without a recording a workflow is in.
#[derive(Debug, Clone)]
struct Home {
    kept: Arc<Kept>,
    /// Where it was when the run stood there last, with the keys down there
    /// that still are.
    stood: Position,
    /// The other keys that were down there, in the order they went up since,
    /// each with its moment.
    gone: Vec<(Held, u64)>,
}

impl Home {
    fn circle(&self) -> u32 {
        led_on(&self.kept, self.stood.circle, &self.gone)
    }

    fn position(&self) -> Position {
        Position {
            circle: self.circle(),
            held: self.stood.held.clone(),
        }
    }
}

/// Where the releases of `gone` lead from `circle` of `kept`'s workflow, by
/// boxes that only switch.
fn led_on(kept: &Kept, circle: u32, gone: &[(Held, u64)]) -> u32 {
    gone.iter().fold(circle, |circle, (held, at)| {
        let position = Position {
            circle,
            held: vec![held.clone()],
        };
        let ran = step(
            &kept.made.workflow,
            &position,
            Event::Release(&held.keys),
            (*at).max(held.since_ms),
        );
        let switches = ran.refused.is_none()
            && kept.idle.contains(&ran.position.circle)
            && ran.taken.iter().all(|exit| exit.steps.is_empty());
        if switches {
            ran.position.circle
        } else {
            circle
        }
    })
}

/// The circle without a recording of each workflow, and the keys that were
/// down there.
#[derive(Debug, Clone, Default)]
pub(super) struct Homes {
    homes: Vec<Home>,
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
            .retain(|home| layers.values().any(|has| same_workflow(&home.kept, has)));
    }

    fn home(&self, kept: &Arc<Kept>) -> Option<&Home> {
        self.homes
            .iter()
            .find(|home| same_workflow(&home.kept, kept))
    }

    /// Where `kept`'s workflow is while no recording of it runs.
    pub(super) fn of(&self, kept: &Arc<Kept>) -> Position {
        self.home(kept).map(Home::position).unwrap_or_default()
    }

    /// The run stands where `kept`'s workflow is from now on: what went up
    /// before led it there and leads nowhere any more.
    pub(super) fn back(&mut self, kept: &Arc<Kept>) -> Position {
        let position = self.of(kept);
        let of_it = |home: &&mut Home| same_workflow(&home.kept, kept);
        if let Some(home) = self.homes.iter_mut().find(of_it) {
            home.stood = position.clone();
            home.gone.clear();
        }
        position
    }

    /// The circle a box led into, `circle` of `kept`'s workflow, or the one
    /// the keys lead on to from there that were down where `began`'s
    /// recording began and went up since.
    pub(super) fn led_on(&self, began: &Arc<Kept>, kept: &Arc<Kept>, circle: u32) -> u32 {
        self.home(began)
            .map_or(circle, |home| led_on(kept, circle, &home.gone))
    }

    /// `kept`'s workflow is at `position` now, where no recording runs,
    /// because of `why`. `remembers`: a press remembered while a dictation
    /// is at work still counts in that circle, so the keys that went up
    /// since lead on from it only afterwards.
    pub(super) fn note(
        &mut self,
        kept: &Arc<Kept>,
        position: &Position,
        why: CircleChange,
        remembers: bool,
    ) {
        if !kept.has_states() {
            return;
        }
        let before = self.of(kept).circle;
        let mut home = Home {
            kept: kept.clone(),
            stood: position.clone(),
            gone: Vec::new(),
        };
        if remembers {
            // Without the key of the press remembered; no key is one of
            // this circle's where its workflow applies for the first time.
            let noted = self.home(kept);
            home.stood.held = noted.map_or_else(Vec::new, |noted| noted.stood.held.clone());
            home.gone = noted.map_or_else(Vec::new, |noted| noted.gone.clone());
        }
        self.homes.retain(|home| !same_workflow(&home.kept, kept));
        if home.circle() != before {
            self.why = Some(why);
        }
        self.homes.push(home);
    }

    /// `keys` went up: a circle that lasts only while they are down
    /// ("switch while held") is left also in a workflow whose keys don't
    /// apply now, or whose recording runs. `current` is the workflow whose
    /// position the run itself moves, where no recording runs.
    pub(super) fn released(&mut self, keys: &str, current: Option<&Arc<Kept>>, now_ms: u64) {
        for home in &mut self.homes {
            if current.is_some_and(|current| same_workflow(current, &home.kept)) {
                continue;
            }
            let before = home.circle();
            let Some(held) = let_go(&mut home.stood, keys) else {
                continue;
            };
            home.gone.push((held, now_ms));
            if home.circle() != before {
                self.why = Some(CircleChange::Switched);
            }
        }
    }

    /// `keys` went down again while `began`'s recording runs, or while a
    /// press is remembered: the circle that lasts while they are down
    /// goes on.
    pub(super) fn pressed(&mut self, keys: &str, began: &Arc<Kept>, now_ms: u64) {
        let of_it = |home: &&mut Home| same_workflow(&home.kept, began);
        let Some(home) = self.homes.iter_mut().find(of_it) else {
            return;
        };
        let same = |(held, _): &(Held, u64)| crate::key_sides::identical_press(&held.keys, keys);
        if let Some(index) = home.gone.iter().rposition(same) {
            let before = home.circle();
            let (held, _) = home.gone.remove(index);
            home.stood.held.push(Held {
                since_ms: now_ms,
                passed: false,
                ..held
            });
            if home.circle() != before {
                self.why = Some(CircleChange::Switched);
            }
        }
    }

    /// What applies, with the keys `held` down by the run. A key down where
    /// another workflow stands is one of them too, also where the run's own
    /// workflow has no such key: its release is still to come, and only it
    /// leads on from there.
    pub(super) fn standing(&self, mut held: Vec<String>) -> Standing {
        for down in self.homes.iter().flat_map(|home| &home.stood.held) {
            let same = |keys: &String| crate::key_sides::identical_press(keys, &down.keys);
            if !held.iter().any(same) {
                held.push(down.keys.clone());
            }
        }
        Standing {
            circles: self
                .homes
                .iter()
                .map(|home| (home.kept.clone(), home.circle()))
                .filter(|(_, circle)| *circle != REST)
                .collect(),
            held,
            why: self.why,
            keys: None,
        }
    }

    /// Whether a workflow with circles beside rest is known.
    pub(super) fn any(&self) -> bool {
        !self.homes.is_empty()
    }
}
