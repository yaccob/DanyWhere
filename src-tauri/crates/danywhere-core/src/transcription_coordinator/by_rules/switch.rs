//! Another workflow's keys apply: the application in front chose another
//! profile, or a person changed the workflow. The rules `switch` and `edit`
//! of `workflow-rules.json`.
//!
//! Where nothing is recorded each workflow stays where it is ([`Homes`]) and
//! goes on hearing the releases of its keys. During a recording the other
//! one's keys apply at once, in its state that means the same
//! ([`ByRules::counterpart`]), so that its keys end it, whatever is recorded.
//! The workflow it was in is asked only as the keys go up that were down then
//! ([`ByRules::is_let_go_of`]): the key that holds a recording always ends it.
//! The changed workflow of the same layer applies after the recording.

use super::*;
use crate::key_reports::Waits;
use crate::workflow::evaluator::{Down, Origin};
use crate::workflow::keys_at::StatePhase;

/// The workflow whose keys apply, with its layer.
type Applies = (Arc<Kept>, Option<String>);

/// Where the run was: in which workflow, its layer and the place.
type Stood = (Arc<Ready>, Option<String>, Place);

/// Where the workflows are whose keys don't apply.
#[derive(Debug, Clone, Default)]
pub(super) struct Homes {
    homes: Vec<(Arc<Ready>, Place)>,
    /// The workflow whose keys apply by the profile, which the run may only
    /// take up at rest.
    applies: Option<Applies>,
    /// The run's own workflow, whose place that one takes in the same layer,
    /// is still another layer's.
    is_followed: bool,
    /// Where the run was before its workflow changed during the recording,
    /// until something happens in the new one.
    before: Option<Stood>,
    /// Where a key holds the recording in the workflow it was pressed in, while
    /// another one's keys apply.
    pub(super) held: Option<Stood>,
}

fn same_workflow(a: &Arc<Kept>, b: &Arc<Kept>) -> bool {
    Arc::ptr_eq(a, b) || a.made.workflow == b.made.workflow
}

impl Homes {
    /// `event` in the workflows whose keys don't apply: only a key that goes
    /// up means something there, and only where it leads.
    pub(super) fn hears(&mut self, event: &Happening, at_ms: u64) {
        let Happening::Release(keys) = event else {
            return;
        };
        for (ready, place) in &mut self.homes {
            *place = ready.evaluator.leads_on(place, keys, at_ms);
        }
    }

    /// Something happened in the workflow whose keys apply.
    pub(super) fn moved(&mut self) {
        self.before = None;
    }

    /// Where each of them is.
    pub(super) fn places(&mut self) -> impl Iterator<Item = &mut Place> {
        let before = self.before.iter_mut().chain(&mut self.held);
        let before = before.map(|(_, _, place)| place);
        self.homes.iter_mut().map(|(_, place)| place).chain(before)
    }

    pub(super) fn all(&self) -> impl Iterator<Item = (&Arc<Ready>, &Place)> {
        self.homes.iter().map(|(ready, place)| (ready, place))
    }

    fn take(&mut self, kept: &Arc<Kept>) -> Option<(Arc<Ready>, Place)> {
        let mut homes = self.homes.iter();
        let at = homes.position(|(ready, _)| same_workflow(&ready.kept, kept))?;
        let (ready, place) = self.homes.remove(at);
        // Drawn alike, another profile's names its keys by other ids.
        let own = (!Arc::ptr_eq(&ready.kept, kept)).then(|| Ready::of(kept));
        Some((own.flatten().map_or(ready, Arc::new), place))
    }

    /// `kept` has a place here, at rest where it had none.
    fn knows(&mut self, kept: &Arc<Kept>) {
        let known = self.take(kept);
        let known = known.or_else(|| Some((Arc::new(Ready::of(kept)?), Place::rest())));
        self.homes.extend(known);
    }

    /// The workflow whose keys apply by the profile.
    pub(super) fn applying(&self) -> Option<&Arc<Kept>> {
        self.applies.as_ref().map(|(kept, _)| kept)
    }

    /// The workflow whose keys apply, where it is one of these.
    fn in_front(&self) -> Option<(&Arc<Ready>, &Place)> {
        let kept = self.applying()?;
        self.all()
            .find(|(ready, _)| same_workflow(&ready.kept, kept))
    }

    fn put(&mut self, ready: Arc<Ready>, place: Place) {
        self.take(&ready.kept);
        self.homes.push((ready, place));
    }
}

/// Where a recording cancelled at `place` leads: the state it began in, with
/// the keys down in it that still are.
pub(super) fn at_the_origin(place: &Place) -> Place {
    let is_there = |down: &&Down| place.origin.down.contains(&down.reported);
    let down = place.down.iter().filter(is_there);
    let down = down.map(|down| Down {
        began: false,
        ..down.clone()
    });
    Place {
        state: place.origin.state,
        recording: Place::rest().recording,
        down: down.collect(),
        ..place.clone()
    }
}

impl ByRules {
    /// The keys of `kept`, the workflow of `layer`, apply from `at` on. What
    /// happened by then happened in the workflow before: what that carries
    /// out. `is_followed`: the one it takes the place of ([`Self::replaced_by`])
    /// is still another layer's.
    pub(super) fn follow(
        &mut self,
        kept: Option<&Arc<Kept>>,
        layer: Option<&str>,
        is_followed: bool,
        at: Instant,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        let Some(kept) = kept else {
            return effects;
        };
        if self.ready.is_some() {
            self.now_ms = self.ms(at).max(self.now_ms);
            self.keys(&mut effects);
        }
        self.homes.is_followed = is_followed;
        self.applies(Some((kept.clone(), layer.map(str::to_string))));
        effects
    }

    /// The run's workflow, where `kept` takes its place in the same layer: that
    /// was changed, or got one of its own.
    pub(super) fn replaced_by(
        &self,
        kept: Option<&Arc<Kept>>,
        layer: Option<&str>,
    ) -> Option<&Arc<Kept>> {
        let before = &self.ready.as_ref()?.kept;
        let is_other = !same_workflow(before, kept?);
        (is_other && self.layer.as_deref() == layer).then_some(before)
    }

    /// A run at rest, in the workflow whose keys apply.
    pub(super) fn anew(&self) -> Self {
        let mut orders = self.orders.clone();
        orders.start_over();
        let mut anew = Self {
            torn: self.torn,
            orders,
            inserting: self.inserting.clone(),
            ..Self::default()
        };
        anew.applies(self.homes.applies.clone());
        anew
    }

    /// Takes up the workflow that applies, as far as it can now; `newly` is
    /// the one that does from now on.
    pub(super) fn applies(&mut self, newly: Option<Applies>) {
        if newly.is_some() {
            self.homes.applies = newly;
        }
        let Some((kept, layer)) = self.homes.applies.clone() else {
            return;
        };
        // A start that waits belongs to the workflow it was asked for in, and
        // its key's release means what it means there.
        if self.records() && matches!(self.orders.recorder(), Recorder::Waits(_)) {
            self.homes.knows(&kept);
            return;
        }
        let same_layer = self.layer == layer;
        if let Some(ready) = &self.ready {
            if same_workflow(&ready.kept, &kept) {
                self.layer = layer;
                // Drawn alike, two may name their keys by other ids: a layer
                // goes with its own. What changed in the same one waits for rest.
                let waits = self.records() && same_layer;
                if !Arc::ptr_eq(&ready.kept, &kept) && !waits {
                    self.ready = Ready::of(&kept).map(Arc::new).or(self.ready.take());
                }
                return;
            }
        }
        if self.records() {
            if !same_layer {
                self.goes_on_in(&kept, layer);
            }
            return;
        }
        if let Some(ready) = self.ready.take() {
            // A changed workflow begins at rest, and the one before is gone,
            // unless another layer follows it still.
            if !same_layer || self.homes.is_followed {
                self.homes.put(ready, self.place.clone());
            }
        }
        self.layer = layer;
        let known = self.homes.take(&kept);
        let known = known.or_else(|| Some((Arc::new(Ready::of(&kept)?), Place::rest())));
        if let Some((ready, place)) = known {
            self.ready = Some(ready);
            self.stands_at(place);
        }
    }

    /// While a start waits, the workflow a person types in with where that is:
    /// the one in front, though the start stays in the one it was asked for in
    /// (`switch`), where that began. None while none waits.
    pub(super) fn typed_in(&self) -> Option<(Arc<Ready>, Place)> {
        if !matches!(self.orders.recorder(), Recorder::Waits(_)) {
            return None;
        }
        let here = self.ready.as_ref()?;
        let other = self.homes.in_front();
        let other = other.filter(|(ready, _)| !same_workflow(&ready.kept, &here.kept));
        Some(match other {
            Some((ready, place)) => (ready.clone(), place.clone()),
            None => (here.clone(), at_the_origin(&self.place)),
        })
    }

    /// The key of a start that waits goes up while another profile's keys apply:
    /// if it starts one there as well, what its release means there counts.
    pub(super) fn waits_no_more_for(&mut self, event: &Happening) {
        let Happening::Release(keys) = event else {
            return;
        };
        let is_it = |down: &Down| down.began && crate::workflow::keys::same_key(&down.keys, keys);
        let waits = matches!(self.orders.recorder(), Recorder::Waits(_));
        if !waits || !self.place.down.iter().any(is_it) {
            return;
        }
        let Some((kept, layer)) = self.homes.applies.clone() else {
            return;
        };
        let here = self.ready.as_ref();
        if here.is_some_and(|ready| !same_workflow(&ready.kept, &kept)) {
            self.goes_on_in(&kept, layer);
        }
    }

    /// The run is where `answer` leads. A key it lets go of says no more
    /// until it was up, which is for whoever reports the keys to know.
    pub(super) fn stands_after(&mut self, answer: Answer) {
        for keys in &answer.let_go {
            self.reports.let_go(keys);
        }
        self.stands_at(answer.place);
    }

    /// The run is at `place` of its workflow from now on.
    pub(super) fn stands_at(&mut self, place: Place) {
        self.place = place;
        let records = self.records();
        self.homes.held.take_if(|_| !records);
        // A press after a lost release holds on while something is recorded.
        self.reports.set_lost_release(match records {
            true => LostRelease::StillHeld,
            false => LostRelease::ReleaseFirst,
        });
        if let Some(ready) = &self.ready {
            let library = ready.kept.made_with.map(|(_, _, library)| library);
            let ours = library == Some(crate::settings::KeyboardImplementation::HandyKeys);
            self.reports.notices_lost_releases(ours);
            let late_ms = if ours { TAKEN_EVERY_MS } else { 0 };
            self.reports.comes_within(late_ms);
            let instructs = StatePhase::from(self.place.recording) == StatePhase::Instruction;
            self.reports.waits_though_held_back(instructs);
            // The key of a start that waits goes on holding its recording if it
            // only slips; one that only asks for it is let go of and pressed.
            let waiting = matches!(self.orders.recorder(), Recorder::Waits(_));
            self.reports.passes_over_noticed(instructs || waiting);
            let held = self.records() && self.is_held();
            self.reports.only_its_own_release(held);
            let holds = waiting && held;
            self.reports.each_press_counts(waiting && !holds);
            let goes_on = |keys: &str| {
                let mut down = self.place.down.iter();
                holds && down.any(|down| down.began && down.reported == keys)
            };
            let held = self.homes.held.iter();
            let held = held.flat_map(|(ready, _, place)| ready.evaluator.release_waits(place));
            let waits = held.chain(ready.evaluator.release_waits(&self.place));
            let waits: Vec<_> = waits.collect();
            let waits = waits.iter().map(|(keys, waits)| match goes_on(keys) {
                true => (keys.as_str(), Waits::Long),
                false => (keys.as_str(), *waits),
            });
            self.reports.set_waits(waits);
        }
    }

    /// The recording goes on in the workflow of `kept`, or stays.
    fn goes_on_in(&mut self, kept: &Arc<Kept>, layer: Option<String>) {
        let Some(ready) = self.ready.clone() else {
            return;
        };
        // Back again with nothing between: where it was.
        let is_back = |before: &mut Stood| same_workflow(&before.0.kept, kept);
        if let Some(before) = self.homes.before.take_if(is_back) {
            // With the keys that went up meanwhile.
            let held = self.homes.held.take_if(is_back);
            let (before, layer, place) = held.unwrap_or(before);
            self.ready = Some(before);
            self.layer = layer;
            self.stands_at(place);
            return;
        }
        let known = self.homes.take(kept);
        let known = known.or_else(|| Some((Arc::new(Ready::of(kept)?), Place::rest())));
        let Some((other, home)) = known else {
            return;
        };
        let Some((place, let_go)) = self.counterpart(&other, &home) else {
            self.homes.put(other, home);
            return;
        };
        for keys in &let_go {
            self.reports.let_go(keys);
        }
        let before = (ready, self.layer.clone(), self.place.clone());
        if self.is_held() {
            self.homes.held.get_or_insert(before.clone());
        }
        self.homes.before.get_or_insert(before);
        self.moves_to((other, layer, place));
    }

    /// The run is there from now on, and the workflow it was in where its
    /// recording came from.
    fn moves_to(&mut self, (ready, layer, place): Stood) {
        if let Some(before) = self.ready.replace(ready) {
            self.homes.put(before, at_the_origin(&self.place));
        }
        self.layer = layer;
        self.stands_at(place);
    }

    /// A key goes up that may hold the recording since before these keys
    /// applied. Where that ends it in the workflow it was pressed in, and in this
    /// one brings no text and leaves no other key that holds it, the run is back
    /// there for it.
    pub(super) fn is_let_go_of(&mut self, event: &Happening, at_ms: u64) {
        let (Happening::Release(_), Some(ready)) = (event, &self.ready) else {
            return;
        };
        let here = ready.evaluator.step(&self.place, event, at_ms);
        let stops = |act: &Act| act.step.action == Action::StopRecording;
        let goes_on = here.place.records() && ready.is_held(&here.place);
        let Some((held, layer, place)) = self.homes.held.take() else {
            return;
        };
        let after = held.evaluator.step(&place, event, at_ms).place;
        if after.records() {
            self.homes.held = Some((held, layer, after));
        } else if !goes_on && !here.acts.iter().any(stops) {
            self.moves_to((held, layer, place));
        }
    }

    /// The place of `other` that means what the run's does in `here`: the
    /// same is recorded, with the most of the keys down and no other one;
    /// first where each is held or not as it is now, then the lowest number.
    /// Where `other` records no such thing (an instruction, without a shortcut
    /// for one), it is where that records what it has, and the instruction goes
    /// along with the end: the keys that apply end every recording that shows.
    /// Another combination on the same main key is another key: what it holds
    /// may be let go of differently. None where there is none: a secret
    /// recording stays where it is until it shows.
    /// Cancelled there, the recording leads back to `home`, where `other` is
    /// now, whose keys are down in it as well.
    fn counterpart(&self, other: &Ready, home: &Place) -> Option<(Place, Vec<String>)> {
        let mine = &self.place;
        let same = crate::key_sides::same_press;
        let of = |keys: &str| mine.down.iter().find(|down| same(&down.keys, keys));
        let shows = |place: &Place| StatePhase::from(place.recording) != StatePhase::Secret;
        let alike = other.places().iter().filter(|place| {
            let mut down = place.down.iter();
            shows(place) && shows(mine) && down.all(|down| of(&down.keys).is_some())
        });
        let best = alike.min_by_key(|place| {
            let as_now = place.down.iter();
            let as_now =
                as_now.filter(|down| of(&down.keys).is_some_and(|mine| mine.held == down.held));
            (
                place.recording != mine.recording,
                std::cmp::Reverse(place.down.len()),
                std::cmp::Reverse(as_now.count()),
                place.state,
            )
        });
        let mut place = best?.clone();
        for down in &mut place.down {
            let mine = of(&down.keys)?;
            down.since_ms = mine.since_ms;
            down.held = mine.held;
            down.held_back = mine.held_back;
            down.began = mine.began;
            down.shows = mine.shows;
        }
        let mut let_go = Vec::new();
        for down in &mine.down {
            let known = place.down.iter().any(|known| same(&known.keys, &down.keys));
            if known {
                continue;
            }
            // The release of one that holds the recording is still to come.
            if !self.is_held() && !home.down.iter().any(|known| same(&known.keys, &down.keys)) {
                let_go.push(down.keys.clone());
            }
        }
        for down in &home.down {
            let known = place.down.iter().any(|known| same(&known.keys, &down.keys));
            if !known {
                place.down.push(down.clone());
            }
        }
        place.modifiers = mine.modifiers;
        place.origin = home.origin.clone();
        place.quiet = home.quiet;
        Some((place, let_go))
    }
}

/// More places than any workflow a person draws has.
const MOST_PLACES: usize = 5_000;

impl Ready {
    /// Whether a key holds the recording at `place`: letting go of the keys
    /// down, now or once their hold times passed, ends it.
    pub(super) fn is_held(&self, place: &Place) -> bool {
        let mut open = vec![place.clone()];
        while let Some(place) = open.pop() {
            if !place.records() {
                return true;
            }
            for down in &place.down {
                let after = |event| self.evaluator.step(&place, &event, down.since_ms);
                let up = after(Happening::Release(down.keys.clone()));
                let held = after(Happening::Hold(down.keys.clone()));
                let held = Some(held).filter(|held| !held.taken.is_empty());
                let ways = [Some(up), held].into_iter().flatten();
                open.extend(ways.map(|after| after.place));
            }
        }
        false
    }

    /// Every place of a recording.
    fn places(&self) -> &[Place] {
        self.places.get_or_init(|| {
            let mut found = vec![Place::rest()];
            let mut at = 0;
            while at < found.len() && found.len() < MOST_PLACES {
                let place = found[at].clone();
                at += 1;
                for event in self.events_at(&place, |_| true) {
                    let mut next = self.evaluator.step(&place, &event, 0).place;
                    next.origin = Origin::default();
                    next.quiet = crate::workflow::REST;
                    next.modifiers = 0;
                    if !found.contains(&next) {
                        found.push(next);
                    }
                }
            }
            found.retain(Place::records);
            found
        })
    }
}
