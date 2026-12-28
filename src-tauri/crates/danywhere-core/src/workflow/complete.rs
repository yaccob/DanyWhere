//! An older workflow made complete.
//!
//! In a complete workflow rest is reached only with no key down. An older
//! file has exits that lead to rest while the key that was pressed is still
//! down; [`complete`] leads each of them through an ordinary circle without
//! a recording first, one for each set of keys down, which the release of
//! those keys leads out of. What rest did as one of them went up, those
//! circles do, and the exit out of rest that waited for it is left out: it
//! can't come any more, and the check would turn the whole workflow down for
//! it. So is a release elsewhere that did nothing. Nothing else changes: a
//! circle that is entered with different keys down on different ways stays
//! one circle, and every number, name and id stays, so that a person finds
//! the workflow they built.
//!
//! A workflow that ran runs once complete, and every step in it that could
//! be reached still can be. Where completing would take one away, or bring an
//! error the older one didn't have, the workflow stays as it was ([`Kept`]).
//! One such: another start key pressed while the end key is still down starts
//! today, and the end key's release has an exit where that leads.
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

use super::checks::{check, errors, CheckContext};
use super::keys::{normalized, release_of_keys, Keys, Up};
use super::model::{Action, Exit, Extra, On, Workflow, OTHER_KEY, REST};
use super::walk::Walk;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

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

/// `workflow` as it is used once read. With the switch on complete, and marked
/// so; as it is where it is marked already. With it off as it is, and one
/// marked as it was before it was completed ([`changing::older`]): the way
/// back.
pub fn whole(workflow: &Workflow) -> Workflow {
    if is_marked(workflow) {
        return match switched_on() {
            true => workflow.clone(),
            false => changing::older(workflow),
        };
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
    #[cfg(any(test, feature = "test-support"))]
    if let Some(on) = testing::says() {
        return on;
    }
    WHEN_READ
}

/// The switch on for one test, or for all of them.
#[cfg(any(test, feature = "test-support"))]
pub(crate) mod testing {
    use std::cell::Cell;

    thread_local!(static ON: Cell<Option<bool>> = const { Cell::new(None) });

    /// Set, every test runs as with the switch on: how the tests are held to
    /// both ([`super::WHEN_READ`]).
    const EVERY_TEST: &str = "DANYWHERE_TEST_COMPLETE_WORKFLOWS";

    /// What the test, or whoever started all of them, says; none for the
    /// switch itself.
    pub(super) fn says() -> Option<bool> {
        static EVERY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let every = || *EVERY.get_or_init(|| std::env::var_os(EVERY_TEST).is_some());
        ON.get().or_else(|| every().then_some(true))
    }

    /// Why `workflow` stays as it was, if it does.
    #[cfg(test)]
    pub(crate) fn stays(workflow: &super::Workflow) -> Option<String> {
        let kept = super::completed(workflow).err()?;
        Some(format!("{kept:?}"))
    }

    /// Whether `circle` is rest for a test that looks for what leads there:
    /// rest itself, or a circle that only waits for the keys still down to go
    /// up before it. So a test finds an end in a complete workflow and in an
    /// older one alike.
    #[cfg(test)]
    pub(crate) fn rests(exits: &[super::Exit], circle: u32) -> bool {
        let mut out = exits.iter().filter(|exit| exit.from == circle).peekable();
        circle == super::REST
            || out.peek().is_some()
                && out.all(|exit| {
                    exit.on == super::On::Release && exit.steps.is_empty() && rests(exits, exit.to)
                })
    }

    /// Runs `check` on this thread as it is with the switch on.
    #[cfg(test)]
    pub(crate) fn switched_on<T>(check: impl FnOnce() -> T) -> T {
        switched(true, check)
    }

    /// Runs `check` on this thread as it is with the switch off.
    #[cfg(test)]
    pub(crate) fn switched_off<T>(check: impl FnOnce() -> T) -> T {
        switched(false, check)
    }

    #[cfg(test)]
    fn switched<T>(on: bool, check: impl FnOnce() -> T) -> T {
        // As it was again after a test that panics, too.
        struct Was(Option<bool>);
        impl Drop for Was {
            fn drop(&mut self) {
                ON.set(self.0);
            }
        }
        let _was = Was(ON.replace(Some(on)));
        check()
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
///
/// As it was where that would take something away ([`Kept`]).
pub fn complete(workflow: &Workflow) -> Workflow {
    completed(workflow).unwrap_or_else(|kept| {
        log::warn!("A workflow stays as it was, not made complete: {kept:?}");
        workflow.clone()
    })
}

/// Why a workflow isn't completed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kept {
    /// This exit could be reached and couldn't any more.
    Loses(String),
    /// It would have this error, by its code, and has none like it.
    Brings(&'static str),
}

fn completed(workflow: &Workflow) -> Result<Workflow, Kept> {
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
    let mut new: Vec<Held> = new.into_iter().collect();
    // The order letting go of the keys, by their names, comes to them in.
    new.sort_by(|a, b| (b.len(), names(b)).cmp(&(a.len(), names(a))));
    let new: Vec<(u32, Held)> = workflow.free_circles().zip(new).collect();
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
            let at_rest = releases_at_rest(workflow);
            if let Some((_, at_rest)) = at_rest
                .iter()
                .find(|(read, _)| Keys::of(&key.name).is_some_and(|key| read.same_key(&key)))
            {
                does_as(&mut release, at_rest);
            }
            complete.exits.push(release);
        }
        // Any other key may be down there as well, and the modifiers of one
        // may go up before it: what rest did then is done here, and the
        // circle goes on waiting. What can't come is left out below.
        for (key, at_rest) in releases_at_rest(workflow) {
            let down = names(held).into_iter().map(|down| Keys::of(&down.name));
            if matches!(release_of_keys(down, &key), Up::Held(_)) {
                continue;
            }
            let mut release = Exit {
                id: ids.fresh(),
                from: *circle,
                to: *circle,
                ..at_rest.clone()
            };
            does_as(&mut release, at_rest);
            complete.exits.push(release);
        }
    }
    let all_new = made_before.is_empty();
    let waiting = new.iter().map(|(circle, _)| *circle);
    let waiting: Vec<u32> = made_before.into_iter().chain(waiting).collect();
    leave_out_impossible(workflow, &mut complete, &waiting, all_new)?;
    let circles = complete.circle_numbers();
    let made = waiting.iter().filter(|circle| circles.contains(circle));
    let made: Vec<Value> = made.map(|circle| Value::from(*circle)).collect();
    complete.extra.insert(COMPLETE.to_string(), made.into());
    match brought(workflow, &complete) {
        Some(error) => Err(Kept::Brings(error)),
        None => Ok(complete),
    }
}

/// Lets `release`, out of a circle that waits, do what `at_rest` did.
fn does_as(release: &mut Exit, at_rest: &Exit) {
    if at_rest.to != REST {
        release.to = at_rest.to;
    }
    release.steps = at_rest.steps.clone();
    release.pieces = at_rest.pieces.clone();
    release.extra = at_rest.extra.clone();
}

/// Leaves out of `complete` the releases that came in `workflow` or are new
/// and can't come, and the new circles nothing leads to for it. An error
/// where one of `workflow`'s did something no other does now: those out of
/// rest are done by the circles that wait (`waiting`), if all of them are
/// new (`all_new`).
///
/// A release comes, too, where its key went down without an exit taking it.
/// One that comes only so stays, and the check then turns the workflow down.
/// While a circle waits, no such press counts: there another key does
/// nothing yet.
fn leave_out_impossible(
    workflow: &Workflow,
    complete: &mut Workflow,
    waiting: &[u32],
    all_new: bool,
) -> Result<(), Kept> {
    let circles = |walk: &Walk| -> BTreeSet<u32> {
        let reached = walk.states.iter().map(|state| state.circle);
        reached.collect()
    };
    let before = Walk::with_every_press(workflow, waiting);
    let reached = circles(&before);
    let mut unreached = workflow.circle_numbers();
    unreached.retain(|circle| !reached.contains(circle));
    let never = |exit: &Exit| {
        let there = workflow.exits.iter().any(|old| old.id == exit.id);
        there && !before.released.contains(&exit.id)
    };
    loop {
        let now = Walk::with_every_press(complete, waiting);
        let reached = circles(&now);
        let lost = |circle: &u32| !reached.contains(circle) && !unreached.contains(circle);
        let (stay, out): (Vec<Exit>, Vec<Exit>) = complete.exits.drain(..).partition(|exit| {
            let comes = exit.on != On::Release || now.released.contains(&exit.id);
            (comes || never(exit)) && !lost(&exit.from) && !lost(&exit.to)
        });
        complete.exits = stay;
        if out.is_empty() {
            return Ok(());
        }
        let loses = out.into_iter().find(|exit| {
            let drawn = workflow.exits.iter().any(|old| old.id == exit.id);
            let nothing = exit.steps.is_empty() && exit.to == exit.from;
            drawn && !nothing && !(exit.from == REST && all_new)
        });
        if let Some(exit) = loses {
            return Err(Kept::Loses(exit.id));
        }
    }
}

/// The first error `complete` has and `workflow` hadn't. What an error is
/// doesn't hang on the system.
fn brought(workflow: &Workflow, complete: &Workflow) -> Option<&'static str> {
    let context = CheckContext::new(KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let (had, has) = (check(workflow, &context), check(complete, &context));
    let mut errors = errors(&has).into_iter();
    let new = errors.find(|error| !had.contains(error));
    new.map(|error| error.code())
}

/// The exits out of rest that wait for a release, each with its keys, which
/// an older workflow could have for the key that led there; of two for one
/// key the first, which the run takes.
fn releases_at_rest(workflow: &Workflow) -> Vec<(Keys, &Exit)> {
    let mut releases: Vec<(Keys, &Exit)> = Vec::new();
    for exit in workflow.exits_from(REST) {
        let key = named(exit).filter(|_| exit.on == On::Release);
        let Some(key) = key.and_then(Keys::of) else {
            continue;
        };
        if !releases.iter().any(|(known, _)| known.same_key(&key)) {
            releases.push((key, exit));
        }
    }
    releases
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

pub(crate) mod changing;

#[cfg(test)]
mod tests;
