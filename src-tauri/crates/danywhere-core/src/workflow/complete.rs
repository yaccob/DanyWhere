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
//! Which keys are down in a circle, [`Down`] says.
//!
//! The coordinator doesn't know such circles: another start key does nothing
//! in them, and the tray and the overlay would tell of a new circle after
//! every dictation. So a workflow is completed as it is read only where the
//! run by the rules decides the dictations ([`switched_on`]), which carries
//! out the complete one: what the page, the checks and the picture have is
//! what runs.
//!
//! Where the coordinator decides, a file's complete workflow is read as it
//! was before ([`changing::older`]): the way back.
//!
//! A workflow is completed once: what [`COMPLETE`] marks stays as it is, or a
//! release a person took away would be back with the next read.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::checks::{check, errors, CheckContext};
use super::down::{named, names, Down, Held};
use super::keys::{release_of_keys, Keys, Up};
use super::model::{Exit, Extra, On, Workflow, REST};
use super::walk::Walk;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;
use crate::transcription_coordinator::DecidedBy;

/// The field that says a workflow was completed, with the numbers of the
/// circles that were made for it.
pub const COMPLETE: &str = "complete";

/// With more keys than a hand holds down an exit stays as it is.
const MOST_DOWN: usize = 6;

/// `workflow` as it is used once read. Where the rules decide
/// ([`switched_on`]): complete, and marked so; as it is where it is marked
/// already. Where the coordinator decides: as it is, and one marked without
/// what completing made ([`changing::older`]).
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

/// Whether a workflow is completed as it is read, and those the lists and the
/// templates make with it: where the run by the rules decides, as chosen at
/// the start ([`DecidedBy::chosen`]).
pub fn switched_on() -> bool {
    DecidedBy::chosen() == DecidedBy::Rules
}

/// The switch on or off for one test, and what tests ask of a complete
/// workflow.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    #[cfg(test)]
    use super::DecidedBy;
    use super::{Exit, On, Workflow, REST};

    /// Why `workflow` stays as it was, if it does.
    #[cfg(test)]
    pub(crate) fn stays(workflow: &Workflow) -> Option<String> {
        let kept = super::completed(workflow).err()?;
        Some(format!("{kept:?}"))
    }

    /// Whether `circle` is rest for a test that looks for what leads there:
    /// rest itself, or a circle that only waits for the keys still down to go
    /// up before it. So a test finds an end in a complete workflow and in an
    /// older one alike.
    pub fn rests(exits: &[Exit], circle: u32) -> bool {
        let mut out = exits.iter().filter(|exit| exit.from == circle).peekable();
        circle == REST
            || out.peek().is_some()
                && out.all(|exit| {
                    exit.on == On::Release && exit.steps.is_empty() && rests(exits, exit.to)
                })
    }

    /// `workflow` with the circles that wait for a release numbered after all
    /// others, in the order the exits lead to them; every other keeps its
    /// number. Which numbers those have hangs on when the workflow was
    /// completed: that alone may differ between two of them.
    pub fn waiting_in_order(workflow: &Workflow) -> Workflow {
        let mut workflow = workflow.clone();
        let waiting = super::made(&workflow);
        let circles = workflow.circle_numbers().into_iter();
        let others = circles.filter(|circle| !waiting.contains(circle));
        let mut next = others.max().unwrap_or(REST);
        let mut numbers = std::collections::BTreeMap::new();
        for exit in &workflow.exits {
            if waiting.contains(&exit.to) && !numbers.contains_key(&exit.to) {
                next += 1;
                numbers.insert(exit.to, next);
            }
        }
        for exit in &mut workflow.exits {
            for circle in [&mut exit.from, &mut exit.to] {
                *circle = numbers.get(circle).copied().unwrap_or(*circle);
            }
        }
        if super::is_marked(&workflow) {
            let mut mark: Vec<u32> = numbers.into_values().collect();
            mark.sort_unstable();
            let mark = serde_json::Value::from(mark);
            workflow.extra.insert(super::COMPLETE.to_string(), mark);
        }
        workflow
    }

    /// Runs `check` on this thread as it is with the switch on.
    #[cfg(test)]
    pub(crate) fn switched_on<T>(check: impl FnOnce() -> T) -> T {
        DecidedBy::Rules.while_it_decides(check)
    }

    /// Runs `check` on this thread as it is with the switch off.
    #[cfg(test)]
    pub(crate) fn switched_off<T>(check: impl FnOnce() -> T) -> T {
        DecidedBy::Coordinator.while_it_decides(check)
    }

    /// Whether the files the window's tests read
    /// (`src/components/settings/workflow/testdata/`,
    /// `src/lib/workflowDiagram/testdata/`) hold workflows completed as they
    /// are read. Those files, and the changes recorded in `byHand.json`, name
    /// states by their numbers, and a complete workflow has more of them. To
    /// write them with it, say so here first.
    #[cfg(test)]
    const FILES_COMPLETE: bool = true;

    /// Runs `check` on this thread with workflows as those files hold them,
    /// whichever run decides.
    #[cfg(test)]
    pub(crate) fn as_in_the_files<T>(check: impl FnOnce() -> T) -> T {
        match FILES_COMPLETE {
            true => switched_on(check),
            false => switched_off(check),
        }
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

/// `workflow` as it runs: one that is marked as it is, so that what is stored
/// and drawn is what runs; an older one complete.
pub fn as_it_runs(workflow: &Workflow) -> Workflow {
    match is_marked(workflow) {
        true => workflow.clone(),
        false => complete(workflow),
    }
}

/// `workflow` with those of the exits `its` that lead to rest with a key down
/// led through the release of it. Every other exit stays as it is. `None` where
/// it can't be.
fn with_its_own(workflow: &Workflow, its: &Its) -> Option<Workflow> {
    completed_for(workflow, Some(its)).ok()
}

/// The exits a change made, changed or alone leads to ([`with_its_own`]).
struct Its<'a> {
    exits: BTreeSet<String>,
    /// The numbers no new circle gets.
    taken: &'a [u32],
    /// The keys down in each circle before the change: one that waits and that
    /// nothing leads to now still waits for those.
    before: Down,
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
    completed_for(workflow, None)
}

/// [`completed`], or for the exits `its` alone ([`with_its_own`]).
fn completed_for(workflow: &Workflow, its: Option<&Its>) -> Result<Workflow, Kept> {
    let down = Down::of(workflow);
    let made_before = made(workflow);
    // The circles that wait for the release of these keys.
    let mut waits: BTreeMap<Held, u32> = BTreeMap::new();
    let had = |circle: &u32| {
        let held = its?.before.in_circle.get(circle)?;
        let keys = held.values();
        let keys = keys.map(|pressed| Some((down.key(&pressed.name)?, pressed.clone())));
        keys.collect::<Option<Held>>()
    };
    for circle in made_before
        .iter()
        .filter(|circle| only_releases(workflow, **circle))
    {
        let held = down.in_circle.get(circle).cloned().or_else(|| had(circle));
        if let Some(held) = held.filter(|held| !held.is_empty()) {
            waits.entry(held).or_insert(*circle);
        }
    }
    let mut through: Vec<(usize, Held)> = Vec::new();
    let mut new: BTreeSet<Held> = BTreeSet::new();
    for (place, exit) in workflow.exits.iter().enumerate() {
        let nothing = exit.from == REST && exit.steps.is_empty();
        let anothers = its.is_some_and(|its| !its.exits.contains(&exit.id));
        if exit.to != REST || nothing || anothers {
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
    if its.is_some() && through.is_empty() {
        return Ok(workflow.clone());
    }
    let mut new: Vec<Held> = new.into_iter().collect();
    // The order letting go of the keys, by their names, comes to them in.
    new.sort_by(|a, b| (b.len(), names(b)).cmp(&(a.len(), names(a))));
    let taken = its.map_or(&[][..], |its| its.taken);
    let free = workflow.free_circles();
    let free = free.filter(|circle| !taken.contains(circle));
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
    let only: Option<Vec<u32>> = its.map(|_| new.iter().map(|(circle, _)| *circle).collect());
    leave_out_impossible(workflow, &mut complete, &waiting, all_new, only.as_deref())?;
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
///
/// With `only`, nothing but what leads out of those circles is left out.
fn leave_out_impossible(
    workflow: &Workflow,
    complete: &mut Workflow,
    waiting: &[u32],
    all_new: bool,
    only: Option<&[u32]>,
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
            only.is_some_and(|only| !only.contains(&exit.from))
                || (comes || never(exit)) && !lost(&exit.from) && !lost(&exit.to)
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
