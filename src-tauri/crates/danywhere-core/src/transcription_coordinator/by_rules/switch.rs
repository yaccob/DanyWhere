//! Another workflow's keys apply: the application in front chose another
//! profile, or a person changed the workflow. The rules `switch` and `edit`
//! of `workflow-rules.json`.
//!
//! Where nothing is recorded each workflow stays where it is ([`Homes`]) and
//! goes on hearing the releases of its keys. During a recording the other
//! one's keys apply at once, in its state that means the same
//! ([`ByRules::counterpart`]); where it has none the recording ends in the
//! workflow it is in, and the other applies after it. So does the changed
//! workflow of the same layer.

use super::*;

/// The workflow whose keys apply, with its layer.
type Applies = (Arc<Kept>, Option<String>);

/// Where the workflows are whose keys don't apply.
#[derive(Debug, Clone, Default)]
pub(super) struct Homes {
    homes: Vec<(Arc<Ready>, Place)>,
    /// The workflow whose keys apply by the profile, which the run may only
    /// take up at rest.
    applies: Option<Applies>,
    /// Where the run was before its workflow changed during the recording,
    /// until something happens in the new one.
    before: Option<(Arc<Ready>, Option<String>, Place)>,
}

fn same_workflow(a: &Arc<Kept>, b: &Arc<Kept>) -> bool {
    Arc::ptr_eq(a, b) || a.made.workflow == b.made.workflow
}

impl Homes {
    /// `event` in the workflows whose keys don't apply: only a key that goes
    /// up means something there, and only where it leads.
    pub(super) fn hears(&mut self, event: &Happening, at_ms: u64) {
        if !matches!(event, Happening::Release(_)) {
            return;
        }
        for (ready, place) in &mut self.homes {
            leads_on(ready, place, event, at_ms);
        }
    }

    /// Something happened in the workflow whose keys apply.
    pub(super) fn moved(&mut self) {
        self.before = None;
    }

    pub(super) fn all(&self) -> impl Iterator<Item = (&Arc<Ready>, &Place)> {
        self.homes.iter().map(|(ready, place)| (ready, place))
    }

    fn take(&mut self, kept: &Arc<Kept>) -> Option<(Arc<Ready>, Place)> {
        let mut homes = self.homes.iter();
        let at = homes.position(|(ready, _)| same_workflow(&ready.kept, kept))?;
        Some(self.homes.remove(at))
    }

    fn put(&mut self, ready: Arc<Ready>, place: Place) {
        self.take(&ready.kept);
        self.homes.push((ready, place));
    }
}

/// `place`, where nothing is recorded, goes where `event`, a release, leads
/// from there, if that does nothing else.
fn leads_on(ready: &Ready, place: &mut Place, event: &Happening, at_ms: u64) {
    let answer = ready.evaluator.step(place, event, at_ms);
    if answer.acts.is_empty() {
        *place = answer.place;
    }
}

impl ByRules {
    /// Where the recording that runs came from: `from`, if it began with
    /// `event`; a release leads on from there.
    pub(super) fn notes_where_it_came_from(
        &mut self,
        from: Place,
        recorded: bool,
        event: &Happening,
        at_ms: u64,
    ) {
        if !self.records() {
            self.came_from = None;
        } else if !recorded {
            self.came_from = Some(from);
        } else if let (Some(ready), Happening::Release(_)) = (&self.ready, event) {
            if let Some(place) = &mut self.came_from {
                leads_on(ready, place, event, at_ms);
            }
        }
    }

    /// The keys of `kept`, the workflow of `layer`, apply from `at` on.
    pub(in super::super) fn follows(
        &mut self,
        kept: Option<&Arc<Kept>>,
        layer: Option<&str>,
        at: Instant,
    ) {
        let Some(kept) = kept else {
            return;
        };
        // What happened by then happened in the workflow before.
        let now = self.ms(at);
        if self.ready.is_some() && now > self.now_ms {
            self.passes(now);
        }
        self.applies(Some((kept.clone(), layer.map(str::to_string))));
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

    /// The hold times that passed by `now_ms`, none of which carries
    /// anything out that wasn't by its own time.
    fn passes(&mut self, now_ms: u64) {
        let Some(ready) = self.ready.clone() else {
            return;
        };
        let time = Happening::TimePassed;
        let answer = ready.evaluator.step(&self.place, &time, now_ms);
        if answer.acts.is_empty() {
            self.stands_after(answer);
        }
    }

    /// Takes up the workflow that applies, as far as it can now; `newly` is
    /// the one that does from now on.
    pub(super) fn applies(&mut self, newly: Option<Applies>) {
        // During a recording another one is taken up only when it is said.
        let anew = newly.is_some();
        if anew {
            self.homes.applies = newly;
        }
        let Some((kept, layer)) = self.homes.applies.clone() else {
            return;
        };
        // A start that waits belongs to the workflow it was asked for in, and
        // its key's release means what it means there.
        let waits = matches!(self.orders.recorder(), Recorder::Waits(_));
        if self.records() && (waits || !anew) {
            return;
        }
        let same_layer = self.layer == layer;
        if let Some(ready) = &self.ready {
            if same_workflow(&ready.kept, &kept) {
                self.layer = layer;
                // Drawn alike, two may name their keys by other ids.
                if !Arc::ptr_eq(&ready.kept, &kept) && !self.records() {
                    self.ready = Ready::of(&kept).map(Arc::new);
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
            // A changed workflow begins at rest, and the one before is gone.
            if !same_layer {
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
        // A press after a lost release holds on while something is recorded.
        self.reports.set_lost_release(match self.records() {
            true => LostRelease::StillHeld,
            false => LostRelease::ReleaseFirst,
        });
        if let Some(ready) = &self.ready {
            let down = self.place.down.iter().map(|down| down.keys.as_str());
            let ends = |keys: &&str| ready.evaluator.release_ends(&self.place, keys);
            self.reports.set_ending(down.filter(ends));
        }
    }

    /// The recording goes on in the workflow of `kept`, or stays.
    fn goes_on_in(&mut self, kept: &Arc<Kept>, layer: Option<String>) {
        let Some(ready) = self.ready.clone() else {
            return;
        };
        // Back again with nothing between: where it was.
        let is_back =
            |before: &mut (Arc<Ready>, Option<String>, Place)| same_workflow(&before.0.kept, kept);
        if let Some((before, layer, place)) = self.homes.before.take_if(is_back) {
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
        let Some((place, let_go)) = self.counterpart(&ready, &other, home.origin) else {
            self.homes.put(other, home);
            return;
        };
        for keys in &let_go {
            self.reports.let_go(keys);
        }
        let origin = Place {
            state: self.place.origin,
            origin: self.place.origin,
            ..Place::rest()
        };
        let before = (ready.clone(), self.layer.take(), self.place.clone());
        self.homes.before.get_or_insert(before);
        self.homes
            .put(ready, self.came_from.take().unwrap_or(origin));
        self.came_from = Some(home);
        self.ready = Some(other);
        self.layer = layer;
        self.stands_at(place);
    }

    /// The place of `other` that means what the run's does in `here`: the
    /// same is recorded, with the most of the keys down and no other one;
    /// first where each is held or not as it is now, then the lowest number.
    /// Another combination on the same main key is another key: what it holds
    /// may be let go of differently. None where the key that holds the
    /// recording would be left out, and where there is none, or where a key held back would be left out.
    fn counterpart(&self, here: &Ready, other: &Ready, home: u32) -> Option<(Place, Vec<String>)> {
        let mine = &self.place;
        let phase = here.evaluator.records(mine.state);
        let same = crate::key_sides::same_press;
        let of = |keys: &str| mine.down.iter().find(|down| same(&down.keys, keys));
        let alike = other.places().iter().filter(|place| {
            let mut down = place.down.iter();
            other.evaluator.records(place.state) == phase
                && down.all(|down| of(&down.keys).is_some())
        });
        let best = alike.min_by_key(|place| {
            let as_now = place.down.iter();
            let as_now =
                as_now.filter(|down| of(&down.keys).is_some_and(|mine| mine.held == down.held));
            (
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
        }
        let mut let_go = Vec::new();
        for down in &mine.down {
            let known = place.down.iter().any(|known| same(&known.keys, &down.keys));
            if known {
                continue;
            }
            // The key that holds the recording ends it when it goes up, also
            // where the profile in front doesn't know it
            // (`app_profiles::HeldKey` keeps its keys as long).
            if down.held_back || (down.began && self.is_held()) {
                return None;
            }
            let_go.push(down.keys.clone());
        }
        place.modifiers = mine.modifiers;
        place.origin = home;
        Some((place, let_go))
    }
}

/// More places than any workflow a person draws has.
const MOST_PLACES: usize = 5_000;

impl Ready {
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
                    next.origin = crate::workflow::REST;
                    next.modifiers = 0;
                    if !found.contains(&next) {
                        found.push(next);
                    }
                }
            }
            found.retain(|place| !self.idle.contains(&place.state));
            found
        })
    }
}
