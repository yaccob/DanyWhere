//! Two workflows played beside each other by the rules: every way of at most
//! two keys down, commands and hold times, up to where a changed box is taken.
//! A state that only waits for a release counts as the one it leads to.
//!
//! One thing hangs on the key and not on the box: a box that only ignores its
//! key hands it on to the app in front, unless the same key does something in
//! another state. So a change at a box on that key can change it. No dictation
//! begins, ends or is lost by it; it is counted and named (`Ways::ignored`).

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use crate::key_combo::Hotkey;
use crate::workflow::complete::changing::waits;
use crate::workflow::evaluator::{Act, Answer, Evaluator, Happening, Place};
use crate::workflow::keys_at::StatePhase;
use crate::workflow::{Action, Exit, On, Workflow};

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
    /// Those at a box that only ignores its key, which goes on to the app in
    /// front on one side alone.
    pub ignored: usize,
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
            // A main key that is down doesn't go down again.
            let main = |keys: &String| keys.parse::<Hotkey>().ok().map(|hotkey| hotkey.key);
            let is_down = |keys: &&String| down.iter().any(|down| main(down) == main(keys));
            let up = presses.iter().filter(|keys| !is_down(keys));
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
            let ignores = |nr: usize| {
                let mut exits = sides[nr].workflow.exits.iter();
                let last = answers[nr].taken.last();
                let exit = last.and_then(|id| exits.find(|exit| exit.id == *id));
                exit.is_some_and(|exit| sides[nr].evaluator.ignores(exit))
            };
            for (nr, (was, is)) in told[0].iter().zip(&told[1]).enumerate() {
                if nr == 2 && was != is && ignores(0) && ignores(1) {
                    ways.ignored += 1;
                    continue;
                }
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

/// What came of the ordinary dictations played after a change.
#[derive(Default, Clone, Debug)]
pub(super) struct Dictations {
    /// Those that end at rest as before, and a second one begins there.
    pub to_rest: usize,
    /// Those the changed box itself is on the way of and that don't, because
    /// what led there is what the change took away or led elsewhere: how
    /// ([`Dictated::without`]), and the ways.
    pub changed: BTreeMap<&'static str, Vec<String>>,
}

/// An ordinary dictation played.
struct Dictated {
    way: String,
    /// The box its start key takes at rest.
    start: Option<String>,
    /// The boxes taken.
    taken: BTreeSet<String>,
    /// Where it stands at its end: the state, the keys down, and what leads on.
    stands: String,
    /// It ended at rest, no key down.
    ended: bool,
    /// The second one began after it, by the same key.
    again: bool,
    /// Another start key of the workflow begins one there.
    another: bool,
    /// What the change took from it, where it doesn't end so that a second one
    /// begins; `None` where nothing did: the run stands where no key leads on.
    without: Option<&'static str>,
}

/// Every ordinary dictation by the keys of `named`, played in `workflow`: a
/// start pressed at rest, tapped or held past its time, ended by its release or
/// by a press of Space or Enter, and the same start again.
fn dictations(workflow: &Workflow, named: &Workflow) -> Vec<Dictated> {
    let evaluator = Evaluator::of(workflow);
    let main = |keys: &str| keys.parse::<Hotkey>().ok().map(|hotkey| hotkey.key);
    const STARTS: [Action; 3] = [
        Action::StartRecording,
        Action::StartSecret,
        Action::StartInstruction,
    ];
    let starts = |act: &Act| STARTS.contains(&act.step.action);
    let presses = |from: Option<u32>| -> BTreeSet<&str> {
        let on_it = named.exits.iter().filter(|exit| exit.on == On::Press);
        let on_it = on_it.filter(|exit| from.is_none_or(|from| exit.from == from));
        on_it.filter_map(|exit| exit.keys.as_deref()).collect()
    };
    let is_end = |keys: &&&str| [main("space"), main("return")].contains(&main(keys));
    let press = |keys: &str| Happening::Press(keys.to_string());
    let release = |keys: &str| Happening::Release(keys.to_string());
    let at_rest = workflow.exits_from(0).filter(|exit| exit.on == On::Press);
    let own: Vec<&str> = at_rest.filter_map(|exit| exit.keys.as_deref()).collect();
    let mut found = Vec::new();
    for start in presses(Some(0)) {
        let mut ways = vec![vec![press(start), Happening::TimePassed, release(start)]];
        for end in presses(None).iter().filter(is_end) {
            ways.push(vec![press(start), release(start), press(end), release(end)]);
            if main(end) != main(start) {
                let held = [press(start), Happening::TimePassed, press(end)];
                ways.push([&held[..], &[release(end), release(start)]].concat());
            }
        }
        for way in ways {
            let (mut place, mut now) = (Place::rest(), NOW);
            let (mut taken, mut again, mut ended) = (BTreeSet::new(), false, false);
            let (mut began, mut stands) = (false, Place::rest());
            for event in way.iter().chain([&press(start)]) {
                ended = place.state == 0 && place.down.is_empty();
                began |= again;
                stands = place.clone();
                now += if *event == Happening::TimePassed {
                    5_000
                } else {
                    20
                };
                let answer = evaluator.step(&place, event, now);
                again = answer.acts.iter().any(starts);
                taken.extend(answer.taken);
                place = answer.place;
            }
            let begins = |keys: &&str| {
                let answer = evaluator.step(&stands, &press(keys), now);
                *keys != start && answer.acts.iter().any(starts)
            };
            let another = own.iter().any(begins);
            let at_rest = evaluator.step(&Place::rest(), &press(start), NOW);
            let out = || workflow.exits_from(stands.state);
            let leads_on = |on: &On| matches!(on, On::Press | On::Time | On::Command);
            let without = if !began {
                Some("its start")
            } else if evaluator.records(stands.state) != StatePhase::Idle {
                Some("its end")
            } else if stands.state != 0 && out().next().is_none() {
                Some("a way out of the state it ends in")
            } else if stands.state != 0 && out().any(|exit| leads_on(&exit.on)) {
                Some("its way to rest: it ends in another state")
            } else {
                None
            };
            let on = |exit: &Exit| {
                let keys = exit.keys.as_deref().unwrap_or_default();
                format!("{} {} {keys} to {}", exit.id, exit.on.name(), exit.to)
            };
            let down: Vec<&String> = stands.down.iter().map(|down| &down.keys).collect();
            let stands = format!(
                "at {}, down {down:?}, out {:?}, a second one {again}, by another key {another}",
                stands.state,
                out().map(on).collect::<Vec<_>>(),
            );
            found.push(Dictated {
                way: format!("{way:?}"),
                start: at_rest.taken.into_iter().next(),
                stands,
                taken,
                ended,
                again,
                another,
                without,
            });
        }
    }
    found
}

/// Every ordinary dictation of `before` that comes to rest does in `after`, and
/// a second one begins. One that takes one of `changed` may lack what the change
/// took from it, but it stands nowhere without a way on either. Where that is
/// its start key, another key on its way may begin one: it ends at rest too, and
/// a start key `after` has begins the second.
pub(super) fn dictations_alike(
    before: &Workflow,
    after: &Workflow,
    changed: &BTreeSet<String>,
) -> Result<Dictations, String> {
    // A key of the changed box alone is pressed all the same.
    let now = dictations(after, before);
    let mut all = Dictations::default();
    let comes_to_rest = |one: &Dictated| one.ended && one.again;
    for (was, is) in dictations(before, before).iter().zip(now) {
        let its = !was.taken.is_disjoint(changed) || !is.taken.is_disjoint(changed);
        let lost = was.start.as_ref().is_some_and(|id| changed.contains(id));
        match is.without.filter(|_| its) {
            _ if !comes_to_rest(was) => {}
            _ if comes_to_rest(&is) => all.to_rest += 1,
            None if lost && is.start.is_none() && is.ended && is.another => {
                let begun = "its start key: another one begins it";
                all.changed.entry(begun).or_default().push(is.way);
            }
            Some(without) => all.changed.entry(without).or_default().push(is.way),
            None => {
                let its = if its { ", by the changed box" } else { "" };
                let Dictated { way, stands, .. } = is;
                return Err(format!(
                    "no way to rest or no second start{its}: {way}, {stands}"
                ));
            }
        }
    }
    Ok(all)
}

/// How many ordinary dictations `workflow` has, and how many of them come to
/// rest with a second one after them.
pub(super) fn count_dictations(workflow: &Workflow) -> (usize, usize) {
    let all = dictations(workflow, workflow);
    (
        all.len(),
        all.iter().filter(|one| one.ended && one.again).count(),
    )
}
