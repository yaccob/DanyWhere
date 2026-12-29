//! Two workflows played beside each other by the rules: every way of at most
//! two keys down, commands and hold times, up to where a changed box is taken.
//! A state that only waits for a release counts as the one it leads to.

use std::collections::{BTreeSet, HashSet, VecDeque};

use crate::workflow::complete::changing::waits;
use crate::workflow::evaluator::{Act, Answer, Evaluator, Happening, Place};
use crate::workflow::{Action, On, Workflow};

/// The time every event happens at: a hold time that runs begins anew then.
const NOW: u64 = 10_000;
const MOST_DOWN: usize = 2;
const MOST_PLACES: usize = 300;

/// What was played on both sides.
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Ways {
    /// Events that did the same.
    pub events: usize,
    /// Those of them that ended at rest with no key down, from elsewhere.
    pub to_rest: usize,
    /// Those of them that began a recording.
    pub begun: usize,
}

struct Side<'w> {
    workflow: &'w Workflow,
    evaluator: Evaluator,
    waits: Vec<u32>,
}

impl<'w> Side<'w> {
    fn of(workflow: &'w Workflow) -> Self {
        Self {
            workflow,
            evaluator: Evaluator::of(workflow),
            waits: waits(workflow),
        }
    }

    fn is_idle(&self, id: &str) -> bool {
        let mut exits = self.workflow.exits.iter();
        let exit = exits.find(|exit| exit.id == id).expect("an exit taken");
        self.waits.contains(&exit.from)
    }

    /// What a person has of `answer`, but for where the workflow is.
    fn told(&self, answer: &Answer) -> [String; 4] {
        let taken = answer.taken.iter().filter(|id| !self.is_idle(id));
        [
            format!("taken {:?}", taken.collect::<Vec<_>>()),
            format!("acts {:?}", answer.acts),
            format!("to_app {}", answer.to_app),
            format!("drops {}", answer.drops_the_work),
        ]
    }
}

/// The state `state` of `workflow` stands for, past those of `waits`.
pub(super) fn past_waiting(workflow: &Workflow, waits: &[u32], state: u32) -> u32 {
    let mut at = state;
    for _ in 0..waits.len() {
        if !waits.contains(&at) {
            break;
        }
        at = workflow.exits_from(at).next().map_or(at, |exit| exit.to);
    }
    at
}

/// `place` as an event at [`NOW`] finds it: a hold time passed or not yet.
fn still(mut place: Place) -> Place {
    for down in &mut place.down {
        down.since_ms = if down.held { 0 } else { NOW };
    }
    for down in &mut place.origin.gone {
        down.since_ms = 0;
    }
    place
}

/// The first difference between `before` and `after` on a way that takes none
/// of `changed`, or a state that only waits in `after` with no key down; else
/// how much was played.
pub(super) fn apart(
    before: &Workflow,
    after: &Workflow,
    changed: &BTreeSet<String>,
) -> Result<Ways, String> {
    let mut ways = Ways::default();
    let sides = [Side::of(before), Side::of(after)];
    let names = |on: On| -> BTreeSet<String> {
        let both = before.exits.iter().chain(&after.exits);
        let on_it = both.filter(|exit| exit.on == on);
        on_it.filter_map(|exit| exit.keys.clone()).collect()
    };
    let (presses, commands) = (names(On::Press), names(On::Command));
    let rest = [Place::rest(), Place::rest()];
    let mut seen = HashSet::from([rest.clone()]);
    let mut open = VecDeque::from([(rest, Vec::<String>::new())]);
    while let Some((places, way)) = open.pop_front() {
        let each = places.iter().flat_map(|place| &place.down);
        let down: BTreeSet<&String> = each.map(|down| &down.keys).collect();
        let mut events: Vec<(Happening, u64)> = Vec::new();
        if down.len() < MOST_DOWN {
            let up = presses.iter().filter(|keys| !down.contains(keys));
            events.extend(up.map(|keys| (Happening::Press(keys.clone()), NOW)));
        }
        let releases = down.iter().map(|keys| Happening::Release((*keys).clone()));
        let asked = commands.iter().map(|name| Happening::Command(name.clone()));
        events.extend(releases.chain(asked).map(|event| (event, NOW)));
        let each = sides.iter().zip(&places);
        let next = each.filter_map(|(side, place)| side.evaluator.next_hold(place));
        if let Some(at) = next.map(|hold| hold.at_ms).min() {
            events.push((Happening::TimePassed, at));
        }
        for (event, at) in events {
            let answers = [0, 1].map(|nr| sides[nr].evaluator.step(&places[nr], &event, at));
            let mut its = answers.iter().flat_map(|answer| &answer.taken);
            if its.any(|id| changed.contains(id)) {
                continue;
            }
            let on_it = || format!("{} then {event:?}", way.join(", "));
            let told = [0, 1].map(|nr| sides[nr].told(&answers[nr]));
            for (was, is) in told[0].iter().zip(&told[1]) {
                if was != is {
                    return Err(format!("{was} -> {is} on {}", on_it()));
                }
            }
            let states = [0, 1].map(|nr| {
                let side = &sides[nr];
                past_waiting(side.workflow, &side.waits, answers[nr].place.state)
            });
            if states[0] != states[1] {
                return Err(format!("state {states:?} on {}", on_it()));
            }
            let stuck = |nr: usize| {
                let place = &answers[nr].place;
                place.down.is_empty() && sides[nr].waits.contains(&place.state)
            };
            if stuck(1) && !stuck(0) {
                return Err(format!("STUCK in a state that waits on {}", on_it()));
            }
            ways.events += 1;
            let is_rest = |place: &Place| {
                *place == Place::rest() || place.state == 0 && place.down.is_empty()
            };
            if is_rest(&answers[1].place) && !is_rest(&places[1]) {
                ways.to_rest += 1;
            }
            let starts = |act: &Act| act.step.action == Action::StartRecording;
            ways.begun += usize::from(answers[1].acts.iter().any(starts));
            let next = answers.map(|answer| still(answer.place));
            if seen.len() < MOST_PLACES && seen.insert(next.clone()) {
                let way = [way.clone(), vec![format!("{event:?}")]].concat();
                open.push_back((next, way));
            }
        }
    }
    Ok(ways)
}
