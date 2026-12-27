//! An older workflow made complete.
//!
//! In a complete workflow rest is reached only with no key down. An older
//! file has exits that lead to rest while the key that was pressed is still
//! down; [`complete`] leads each of them through an ordinary circle without
//! a recording first, one for each set of keys down, which the release of
//! those keys leads out of. Nothing else changes: a circle that is entered
//! with different keys down on different ways stays one circle, an exit that
//! can never happen stays, and every number, name and id stays, so that a
//! person finds the workflow they built.
//!
//! Which keys are down is what is down on every way into a circle, of the
//! keys whose release it has an exit for: any other may have gone up. "Any
//! other key" ([`OTHER_KEY`]) has no release a workflow could name, so it
//! doesn't count.
//!
//! The run doesn't know such circles yet: another start key does nothing in
//! them, and the tray and the overlay would tell of a new circle after every
//! dictation. Until it carries out the complete workflow, nothing is
//! completed as it is read ([`WHEN_READ`]).
//!
//! A workflow is completed once: what [`COMPLETE`] marks stays as it is, or a
//! release a person took away would be back with the next read.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde_json::Value;

use super::keys::{normalized, Keys};
use super::model::{Action, Exit, Extra, On, Workflow, OTHER_KEY, REST};

/// The field that says a workflow was completed, with the numbers of the
/// circles that were made for it.
pub const COMPLETE: &str = "complete";

/// The one switch: whether a workflow is completed as it is read, and those
/// the lists and the templates make with it. Off until the run carries out
/// the complete workflow (`transcription_coordinator/workflow_waiting_tests.rs`
/// says what is missing).
const WHEN_READ: bool = false;

/// With more keys than a hand holds down an exit stays as it is.
const MOST_DOWN: usize = 6;

/// `workflow` as it is used once read: complete, and marked so; as it is
/// where it is marked already, and while [`WHEN_READ`] is off.
pub fn whole(workflow: &Workflow) -> Workflow {
    if is_marked(workflow) {
        return workflow.clone();
    }
    anew(workflow)
}

/// [`whole`] for one that got exits since it was completed.
pub fn anew(workflow: &Workflow) -> Workflow {
    if !switched_on() {
        return workflow.clone();
    }
    complete(workflow)
}

/// Whether a workflow is completed as it is read ([`WHEN_READ`]).
pub fn switched_on() -> bool {
    #[cfg(test)]
    if testing::is_on() {
        return true;
    }
    WHEN_READ
}

/// The switch on for one test.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::Cell;

    thread_local!(static ON: Cell<bool> = const { Cell::new(false) });

    pub(super) fn is_on() -> bool {
        ON.get()
    }

    /// Runs `check` on this thread as it is with the switch on.
    pub(crate) fn switched_on(check: impl FnOnce()) {
        // Off again after a test that panics, too.
        struct Off;
        impl Drop for Off {
            fn drop(&mut self) {
                ON.set(false);
            }
        }
        let _off = Off;
        ON.set(true);
        check();
    }
}

/// Whether `workflow` is marked as complete.
pub fn is_marked(workflow: &Workflow) -> bool {
    workflow.extra.get(COMPLETE).and_then(circles_of).is_some()
}

/// The circles a mark ([`COMPLETE`]) names; `None` for one this version
/// can't read, which counts as none.
pub fn circles_of(mark: &Value) -> Option<Vec<u32>> {
    let numbers = mark.as_array()?.iter();
    numbers
        .map(|number| u32::try_from(number.as_u64()?).ok())
        .collect()
}

/// `workflow` with every exit into rest that leaves a key down led through
/// the release of it, and marked so. The circles take the next free numbers,
/// those with the most keys down first; one made before is used again.
pub fn complete(workflow: &Workflow) -> Workflow {
    let down = Down::of(workflow);
    let made_before = made(workflow);
    // The circles that wait for the release of these keys.
    let mut waits: BTreeMap<Held, u32> = BTreeMap::new();
    for &circle in &made_before {
        if let Some(held) = down.in_circle.get(&circle).filter(|held| !held.is_empty()) {
            if only_releases(workflow, circle) {
                waits.entry(held.clone()).or_insert(circle);
            }
        }
    }
    let mut through: Vec<(usize, Held)> = Vec::new();
    let mut new: BTreeSet<Held> = BTreeSet::new();
    for (place, exit) in workflow.exits.iter().enumerate() {
        let nothing = exit.from == REST && exit.steps.is_empty();
        if exit.to != REST || nothing {
            continue;
        }
        let Some(held) = down.after(exit).filter(|held| !held.is_empty()) else {
            continue;
        };
        if held.len() > MOST_DOWN {
            log::warn!("The workflow's exit {} leaves too many keys down", exit.id);
            continue;
        }
        for some in parts(&held) {
            if !waits.contains_key(&some) {
                new.insert(some);
            }
        }
        through.push((place, held));
    }
    let mut taken: BTreeSet<u32> = workflow.circle_numbers().into_iter().collect();
    taken.extend(workflow.circle_names.keys());
    let highest = taken.last().copied().unwrap_or(REST);
    // After the highest one those left out below it.
    let free = (highest..=u32::MAX)
        .chain(REST..highest)
        .filter(|circle| !taken.contains(circle));
    let mut new: Vec<Held> = new.into_iter().collect();
    // The order letting go of the keys, by their names, comes to them in.
    new.sort_by(|a, b| (b.len(), names(b)).cmp(&(a.len(), names(a))));
    let new: Vec<(u32, Held)> = free.zip(new).collect();
    waits.extend(new.iter().map(|(circle, held)| (held.clone(), *circle)));
    let mut complete = workflow.clone();
    for (place, held) in through {
        complete.exits[place].to = waits[&held];
    }
    let mut ids = Ids::of(workflow);
    for (circle, held) in &new {
        for key in names(held) {
            let mut left = held.clone();
            left.retain(|_, pressed| pressed != key);
            let mut release = Exit {
                id: ids.fresh(),
                from: *circle,
                on: On::Release,
                keys: Some(key.name.clone()),
                ms: None,
                to: waits.get(&left).copied().unwrap_or(REST),
                steps: Vec::new(),
                pieces: None,
                extra: Extra::new(),
            };
            // What rest did as the key went up it does here: there the key
            // is up by then.
            if let Some(at_rest) = at_rest(workflow, key) {
                if at_rest.to != REST {
                    release.to = at_rest.to;
                }
                release.steps = at_rest.steps.clone();
                release.pieces = at_rest.pieces.clone();
                release.extra = at_rest.extra.clone();
            }
            complete.exits.push(release);
        }
    }
    let made = made_before
        .into_iter()
        .chain(new.iter().map(|(circle, _)| *circle));
    let made: Vec<Value> = made.map(Value::from).collect();
    complete.extra.insert(COMPLETE.to_string(), made.into());
    complete
}

/// The exit out of rest that waits for the release of `key`, which an older
/// workflow could have for the key that led there.
fn at_rest<'w>(workflow: &'w Workflow, key: &Pressed) -> Option<&'w Exit> {
    let key = Keys::of(&key.name)?;
    let mut releases = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Release);
    releases.find(|exit| {
        let read = named(exit).and_then(Keys::of);
        read.is_some_and(|read| read.same_key(&key))
    })
}

/// Whether releases without a step are all that leads out of `circle`.
fn only_releases(workflow: &Workflow, circle: u32) -> bool {
    let mut exits = workflow.exits_from(circle).peekable();
    exits.peek().is_some() && exits.all(|exit| exit.on == On::Release && exit.steps.is_empty())
}

/// The circles [`complete`] made in `workflow`.
fn made(workflow: &Workflow) -> Vec<u32> {
    let mark = workflow.extra.get(COMPLETE);
    mark.and_then(circles_of).unwrap_or_default()
}

/// The combination a key that is down was pressed as.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Pressed {
    normalized: String,
    name: String,
}

/// The keys down, each by its place in [`Down::keys`]: a combination is its
/// main key, so of two on one key only one is down.
type Held = BTreeMap<usize, Pressed>;

/// The combinations of `held` in their order.
fn names(held: &Held) -> Vec<&Pressed> {
    let mut names: Vec<&Pressed> = held.values().collect();
    names.sort();
    names
}

/// Every set of some of `held`, itself among them, none empty.
fn parts(held: &Held) -> Vec<Held> {
    (1..1usize << held.len())
        .map(|some| {
            let keys = held.iter().enumerate();
            keys.filter(|(at, _)| some & (1 << at) != 0)
                .map(|(_, (key, pressed))| (*key, pressed.clone()))
                .collect()
        })
        .collect()
}

/// The keys down in both, one pressed as another combination on the other
/// way by the first of their names.
fn in_both(a: &Held, b: &Held) -> Held {
    a.iter()
        .filter_map(|(key, pressed)| Some((*key, pressed.min(b.get(key)?).clone())))
        .collect()
}

/// The keys that are down in each circle whichever way leads into it.
struct Down {
    /// The keys the exits press, each once.
    keys: Vec<Keys>,
    in_circle: HashMap<u32, Held>,
}

impl Down {
    fn of(workflow: &Workflow) -> Self {
        let mut keys: Vec<Keys> = Vec::new();
        for exit in workflow.exits.iter().filter(|exit| exit.on == On::Press) {
            let read = named(exit).and_then(Keys::of);
            let new = read.filter(|read| !keys.iter().any(|known| known.same_key(read)));
            keys.extend(new);
        }
        let mut down = Self {
            keys,
            in_circle: HashMap::from([(REST, Held::new())]),
        };
        let mut open = VecDeque::from([REST]);
        // Every circle again whenever one of its keys turns out not to be
        // sure: each has only finitely many to lose.
        while let Some(circle) = open.pop_front() {
            for exit in workflow.exits_from(circle) {
                let Some(mut after) = down.after(exit) else {
                    continue;
                };
                let released: Vec<usize> = workflow
                    .exits_from(exit.to)
                    .filter(|exit| exit.on == On::Release)
                    .filter_map(|exit| down.key(named(exit)?))
                    .collect();
                after.retain(|key, _| released.contains(key) && exit.to != REST);
                let sure = match down.in_circle.get(&exit.to) {
                    Some(known) => in_both(known, &after),
                    None => after,
                };
                if down.in_circle.get(&exit.to) != Some(&sure) {
                    down.in_circle.insert(exit.to, sure);
                    open.push_back(exit.to);
                }
            }
        }
        down
    }

    fn key(&self, name: &str) -> Option<usize> {
        let read = Keys::of(name)?;
        self.keys.iter().position(|known| known.same_key(&read))
    }

    /// The keys surely down once `exit` was taken; `None` where nothing leads
    /// to its circle or it can't happen there.
    fn after(&self, exit: &Exit) -> Option<Held> {
        let mut held = self.in_circle.get(&exit.from)?.clone();
        let name = named(exit).unwrap_or_default();
        if let Some(key) = self.key(name) {
            let pressed = Pressed {
                normalized: normalized(name),
                name: name.to_string(),
            };
            match exit.on {
                On::Press if held.contains_key(&key) => return None,
                On::Press => {
                    held.insert(key, pressed);
                }
                On::Time => {
                    held.entry(key).or_insert(pressed);
                }
                On::Release => {
                    held.remove(&key);
                }
                _ => {}
            }
        }
        // Handed on to the app in front, a key is no longer the workflow's.
        for step in &exit.steps {
            if step.action == Action::PassKey {
                if let Some(key) = step.key.as_deref().and_then(|name| self.key(name)) {
                    held.remove(&key);
                }
            }
        }
        Some(held)
    }
}

/// The combination `exit` waits for; `None` for any other key, a command and
/// an event this version doesn't know.
fn named(exit: &Exit) -> Option<&str> {
    let name = exit.keys.as_deref()?.trim();
    let of_a_key = matches!(exit.on, On::Press | On::Release | On::Time);
    (of_a_key && name != OTHER_KEY).then_some(name)
}

/// The next free ids, `x1`, `x2` and so on, after the highest there is.
struct Ids {
    last: u64,
}

impl Ids {
    fn of(workflow: &Workflow) -> Self {
        let number = |id: &str| id.strip_prefix('x')?.parse::<u64>().ok();
        let numbers = workflow.exits.iter().filter_map(|exit| number(&exit.id));
        Self {
            last: numbers.max().unwrap_or_default(),
        }
    }

    fn fresh(&mut self) -> String {
        self.last = self.last.saturating_add(1);
        format!("x{}", self.last)
    }
}

#[cfg(test)]
mod tests;
