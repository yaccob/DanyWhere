//! Another key for one box ([`Edit::ChangeKey`]). A box is one press on one
//! way: what changes is that press, with the hold times and releases of its
//! key on the ways it leads to, and nothing else, whatever other boxes are on
//! the same key.
//!
//! Which boxes belong to a press, and which can still come, only the walk
//! says ([`Walk::of_keys`], by the workflow's rules). It is asked of the
//! workflow with the press on a key of its own ([`Marked`]), so that the key
//! down by this press is told apart from the same key down by another
//! ([`Way`]).
//!
//! Where a state is come to by other ways, too, on which the old key is down,
//! or the new one waited for, the changed way gets a state of its own, with
//! its own hold time and release ([`own_states`]); so nothing the other ways
//! need goes, and no exit is left that can't come. Every other state is
//! changed where it is. Rest is one, so there both releases stand side by
//! side.
//!
//! A hold time or a release that is changed changes the presses it belongs to
//! ([`presses_of`]).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::{decide, fresh_id, noted_origins, Edit, Exit, News, Refused, LIKE, STANDS_FOR};
use crate::end_keys::EndChoice;
use crate::key_combo::Hotkey;
use crate::workflow::checks::same_event;
use crate::workflow::from_lists::Origin;
use crate::workflow::keys::Keys;
use crate::workflow::model::{Action, On, Workflow, REST};
use crate::workflow::walk::{Walk, WalkState};

/// Refused: the box named after it is on the key already, in the same state.
const KEY_IN_STATE: &str = "key-in-state";

/// `edit`, one of a box's key, by the presses that box belongs to: a hold time
/// or a release may be of a state that a change makes anew
/// (`complete::changing`), the press never is. Any other as it is.
pub(super) fn by_its_presses(workflow: &Workflow, edit: &Edit) -> Result<Edit, Refused> {
    let Edit::ChangeKey { exits, keys } = edit else {
        return Ok(edit.clone());
    };
    Ok(Edit::ChangeKey {
        exits: presses_of(workflow, exits)?,
        keys: keys.clone(),
    })
}

/// The key the boxes `exits` are on, as the first of them names it.
pub(in crate::workflow) fn key_of(workflow: &Workflow, exits: &[String]) -> Option<String> {
    let mut all = workflow.exits.iter();
    let first = all.find(|exit| exits.contains(&exit.id))?;
    first.keys.as_deref().map(|keys| keys.trim().to_string())
}

/// Puts the boxes `exits`, with what belongs to their presses, on the key
/// `to`; none of the numbers `news` knows goes to a state made for it.
pub(super) fn change(
    workflow: &mut Workflow,
    exits: &[String],
    to: &str,
    news: &mut News,
) -> Result<(), Refused> {
    let to = to.trim();
    let changed = presses_of(workflow, exits)?;
    refuse_one_there(workflow, &changed, to)?;
    // The boxes drawn as one are on one key, and a release belongs to every
    // combination of its main key: those change together.
    let mut left = changed;
    while let Some(first) = left.first().cloned() {
        let old = key_of(workflow, std::slice::from_ref(&first));
        let old = old.as_deref().and_then(Keys::of);
        let together: BTreeSet<String> = workflow
            .exits
            .iter()
            .filter(|exit| left.contains(&exit.id))
            .filter(|exit| {
                let its = names(exit).zip(old.as_ref());
                exit.id == first || its.is_some_and(|(a, b)| a.same_key(b))
            })
            .map(|exit| exit.id.clone())
            .collect();
        left.retain(|id| !together.contains(id));
        let is_press = |id: &String| {
            let exit = workflow.exits.iter().find(|exit| exit.id == *id);
            exit.is_some_and(|exit| exit.on == On::Press)
        };
        match (old, Keys::of(to)) {
            (Some(old), Some(new)) if together.iter().all(is_press) => {
                lead_apart(workflow, &together, (&old, &new), to, news);
            }
            // Any other key, a release that no press here belongs to, and a
            // key that doesn't read, which the checks refuse.
            _ => {
                for exit in &mut workflow.exits {
                    if together.contains(&exit.id) {
                        *exit = Exit {
                            keys: Some(to.to_string()),
                            ..exit.clone()
                        };
                    }
                }
            }
        }
    }
    Ok(())
}

/// The presses the boxes `exits` belong to, each once: a press is its own, a
/// hold time or a release belongs to those whose key is down there. One that
/// no press belongs to stands for itself.
fn presses_of(workflow: &Workflow, exits: &[String]) -> Result<Vec<String>, Refused> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |id: &str| {
        if !found.iter().any(|known| known == id) {
            found.push(id.to_string());
        }
    };
    for id in exits {
        let at = workflow.exits.iter().position(|exit| exit.id == *id);
        let at = at.ok_or_else(|| Refused::new(format!("exit-not-found:{id}")))?;
        let exit = &workflow.exits[at];
        if exit.on == On::Command {
            return Err(Refused::new(format!("key-not-found:{id}")));
        }
        let key = names(exit).filter(|_| matches!(exit.on, On::Release | On::Time));
        let mut presses = Vec::new();
        if let Some(key) = key {
            for (press, one) in workflow.exits.iter().enumerate() {
                let is_its = names(one).is_some_and(|keys| keys.same_key(&key));
                if one.on != On::Press || !is_its {
                    continue;
                }
                let own = BTreeSet::from([press]);
                let marked = Marked::of(workflow, own, &key, one.keys.as_deref());
                let way = marked.map(|marked| Way::through(&marked, (&key, None)));
                if way.is_some_and(|way| way.taken.contains(&at)) {
                    presses.push(one.id.as_str());
                }
            }
        }
        if presses.is_empty() {
            presses.push(id);
        }
        presses.into_iter().for_each(&mut add);
    }
    Ok(found)
}

/// Refuses the key `to` for `changed` where another box of the same state is
/// on it: a press can't mean two things.
fn refuse_one_there(workflow: &Workflow, changed: &[String], to: &str) -> Result<(), Refused> {
    for exit in workflow.exits.iter().filter(|e| changed.contains(&e.id)) {
        let now = Exit {
            keys: Some(to.to_string()),
            ..exit.clone()
        };
        let mut others = workflow.exits_from(exit.from);
        let there = others.find(|other| !changed.contains(&other.id) && same_event(other, &now));
        if let Some(there) = there {
            return Err(Refused::new(format!("{KEY_IN_STATE}:{}", there.id)));
        }
    }
    Ok(())
}

/// The combination `exit` names, by its keys.
fn names(exit: &Exit) -> Option<Keys> {
    Keys::of(exit.keys.as_deref()?).filter(|_| exit.on != On::Command)
}

/// Whether `exit` waits for the release or the hold time of `key`.
fn waits_for(exit: &Exit, key: &Keys) -> bool {
    matches!(exit.on, On::Release | On::Time) && names(exit).is_some_and(|keys| keys.same_key(key))
}

/// Whether a step of `exit` hands `key` on to the app in front.
fn hands_on(exit: &Exit, key: &Keys) -> bool {
    exit.steps.iter().any(|step| {
        let named = step.key.as_deref().and_then(Keys::of);
        step.action == Action::PassKey && named.is_some_and(|named| named.same_key(key))
    })
}

/// `exit` as the changed way has it: on `to`, where `on_it`, and handing `to`
/// on where it handed on the key `old`.
fn renamed(exit: &Exit, on_it: bool, old: &Keys, to: &str) -> Exit {
    let mut exit = exit.clone();
    if on_it {
        exit.keys = Some(to.to_string());
    }
    for step in &mut exit.steps {
        let named = step.key.as_deref().and_then(Keys::of);
        if step.action == Action::PassKey && named.is_some_and(|named| named.same_key(old)) {
            step.key = Some(to.to_string());
        }
    }
    exit
}

/// A workflow with some presses on a key nothing else is on. What waits for
/// the old key waits for that one, too, by an exit of its own beside it.
struct Marked {
    workflow: Workflow,
    key: Keys,
    name: String,
    presses: BTreeSet<usize>,
    /// The exits added, from the place after the last there was, each by the
    /// place of the one it stands beside.
    beside: Vec<usize>,
}

impl Marked {
    /// `workflow` with `presses`, on the key `old`, marked by a key with the
    /// modifiers of `to`; `None` where every key is taken.
    fn of(
        workflow: &Workflow,
        presses: BTreeSet<usize>,
        old: &Keys,
        to: Option<&str>,
    ) -> Option<Self> {
        let (name, key) = free_key(workflow, to?)?;
        let mut marked = workflow.clone();
        for &place in &presses {
            marked.exits[place] = renamed(&marked.exits[place], true, old, &name);
        }
        let mut beside = Vec::new();
        for (place, exit) in workflow.exits.iter().enumerate() {
            if waits_for(exit, old) {
                let mut other = renamed(exit, true, old, &name);
                other.id = format!("{}'", exit.id);
                marked.exits.push(other);
                beside.push(place);
            }
        }
        Some(Self {
            workflow: marked,
            key,
            name,
            presses,
            beside,
        })
    }
}

/// A key no exit of `workflow` is on, nor `to`, with the modifiers of `to`.
fn free_key(workflow: &Workflow, to: &str) -> Option<(String, Keys)> {
    let modifiers = to.parse::<Hotkey>().ok()?.modifiers;
    let taken: Vec<Keys> = workflow
        .exits
        .iter()
        .filter_map(names)
        .chain(Keys::of(to))
        .collect();
    let function = (1..=20).rev().map(|nr| format!("f{nr}"));
    let letters = ('a'..='z').chain('0'..='9').map(String::from);
    function.chain(letters).find_map(|name| {
        let key = name.parse::<Hotkey>().ok()?.key;
        let name = Hotkey::new(modifiers, key).ok()?.to_handy_string_for(true);
        let keys = Keys::of(&name)?;
        let free = !taken.iter().any(|taken| taken.same_key(&keys));
        free.then_some((name, keys))
    })
}

/// Where presses lead while their key is down, and where every other way does.
/// Exits are named by their place in the workflow; one that waits for the old
/// key counts for both, here for the key of the presses, elsewhere for the
/// same key down by another press.
#[derive(Default)]
struct Way {
    states: BTreeSet<u32>,
    taken: BTreeSet<usize>,
    /// The states other ways come to, and those of them in which the old key,
    /// or the new one, is down.
    others: BTreeSet<u32>,
    others_on_old: BTreeSet<u32>,
    others_on_new: BTreeSet<u32>,
    others_take: BTreeSet<usize>,
    /// The walk was cut off: what isn't found may come all the same.
    cut: bool,
}

impl Way {
    /// The ways of `marked`, whose presses were on the key `old` and are to be
    /// on `new`: that one can't go down a second time while they hold it.
    fn through(marked: &Marked, (old, new): (&Keys, Option<&Keys>)) -> Self {
        let before = marked.workflow.exits.len() - marked.beside.len();
        let mut asked = vec![marked.key.clone(), old.clone()];
        asked.extend(new.cloned());
        let walk = Walk::of_keys(&marked.workflow, asked);
        let down = |state: &WalkState, key: &Keys| {
            let held = state.keys().into_iter().filter(|name| *name != marked.name);
            let mut held = held.filter_map(Keys::of);
            held.any(|held| held.same_key(key))
        };
        let holds = |state: &WalkState| state.keys().contains(&marked.name.as_str());
        let mut way = Self {
            cut: !walk.cut.is_empty(),
            ..Self::default()
        };
        let mut seen = BTreeSet::from([(0, false)]);
        let mut open = VecDeque::from([(0, false)]);
        while let Some((at, on_it)) = open.pop_front() {
            let state = &walk.states[at];
            if on_it {
                way.states.insert(state.circle);
            } else {
                way.others.insert(state.circle);
                if down(state, old) {
                    way.others_on_old.insert(state.circle);
                }
                if new.is_some_and(|new| down(state, new)) {
                    way.others_on_new.insert(state.circle);
                }
            }
            for (&to, &by) in walk.edges[at].iter().zip(&walk.by[at]) {
                let after = &walk.states[to];
                if holds(after) && new.is_some_and(|new| down(after, new)) {
                    continue;
                }
                let next = match by {
                    None => on_it,
                    Some(place) => {
                        let beside = place.checked_sub(before).map(|nr| marked.beside[nr]);
                        let exit = &marked.workflow.exits[place];
                        // Of the two that wait each for its own key alone.
                        let of_the_presses = beside.is_some();
                        if (of_the_presses || waits_for(exit, old)) && of_the_presses != on_it {
                            continue;
                        }
                        let place = beside.unwrap_or(place);
                        if on_it {
                            way.taken.insert(place);
                        } else {
                            way.others_take.insert(place);
                        }
                        let begins = marked.presses.contains(&place);
                        begins || on_it && goes_on(&marked.workflow.exits[place], old)
                    }
                };
                // Up it is on no way any more, whether an exit took that or not.
                let next = next && holds(after);
                if seen.insert((to, next)) {
                    open.push_back((to, next));
                }
            }
        }
        way
    }
}

/// Whether where `exit` leads is still on the way of a press on the key
/// `old`: not once that key goes up, goes on to the app in front or goes down
/// anew, nor beyond rest.
fn goes_on(exit: &Exit, old: &Keys) -> bool {
    let of_it = names(exit).is_some_and(|keys| keys.same_key(old));
    let ends = of_it && matches!(exit.on, On::Release | On::Press);
    exit.from != REST && !ends && !hands_on(exit, old)
}

/// The states in which the way of `presses` can't stay beside the others: the
/// old key is down there by another press, or something waits for the new one;
/// and those from which it goes on to such a state by an exit another way
/// takes as well. Rest is never one.
fn own_states(workflow: &Workflow, way: &Way, old: &Keys, new: &Keys) -> BTreeSet<u32> {
    let both = way.states.intersection(&way.others);
    let both: Vec<u32> = both.copied().filter(|circle| *circle != REST).collect();
    let meets = |circle: u32| {
        workflow.exits_from(circle).any(|exit| {
            let on_old = waits_for(exit, old)
                || hands_on(exit, old) && !names(exit).is_some_and(|keys| keys.same_key(old));
            on_old && way.others_on_old.contains(&circle)
                || waits_for_new(exit, old, new) && way.others_on_new.contains(&circle)
        })
    };
    let mut own: BTreeSet<u32> = both.iter().copied().filter(|&nr| meets(nr)).collect();
    loop {
        let parts = |circle: u32| {
            workflow.exits.iter().enumerate().any(|(place, exit)| {
                exit.from == circle
                    && own.contains(&exit.to)
                    && goes_on(exit, old)
                    && way.taken.contains(&place)
                    && way.others_take.contains(&place)
            })
        };
        let more: Vec<u32> = both
            .iter()
            .copied()
            .filter(|circle| !own.contains(circle) && parts(*circle))
            .collect();
        if more.is_empty() {
            return own;
        }
        own.extend(more);
    }
}

/// Whether `exit` waits for the release or the hold time of `new` alone.
fn waits_for_new(exit: &Exit, old: &Keys, new: &Keys) -> bool {
    waits_for(exit, new) && !waits_for(exit, old)
}

/// Puts `presses`, all on the key `old`, on `to`, which reads as `new`, with
/// what belongs to them.
fn lead_apart(
    workflow: &mut Workflow,
    presses: &BTreeSet<String>,
    (old, new): (&Keys, &Keys),
    to: &str,
    news: &mut News,
) {
    let places = workflow.exits.iter().enumerate();
    let places: BTreeSet<usize> = places
        .filter(|(_, exit)| presses.contains(&exit.id))
        .map(|(place, _)| place)
        .collect();
    let way = match Marked::of(workflow, places.clone(), old, Some(to)) {
        Some(marked) => Way::through(&marked, (old, Some(new))),
        None => Way::default(),
    };
    let own = own_states(workflow, &way, old, new);
    let mut numbers: BTreeMap<u32, u32> = BTreeMap::new();
    for circle in own {
        numbers.insert(circle, news.another(workflow));
    }
    let own_of = |circle: u32| numbers.get(&circle).copied();
    let leads = |exit: &Exit| own_of(exit.to).unwrap_or(exit.to);

    let mut exits: Vec<Exit> = Vec::new();
    let mut copies: Vec<(usize, Exit)> = Vec::new();
    for (place, exit) in workflow.exits.iter().enumerate() {
        let changed = places.contains(&place);
        let there = way.states.contains(&exit.from);
        let waits = waits_for(exit, old);
        let of_another = names(exit).is_some_and(|keys| keys.same_key(old)) && !waits;
        if let Some(from) = own_of(exit.from) {
            // What can come on this way alone, and what this version can't
            // tell of.
            let comes = way.taken.contains(&place) || way.cut || !is_followed(exit);
            if comes && !waits_for_new(exit, old, new) {
                let mut copy = match changed || !of_another {
                    true => renamed(exit, changed || waits, old, to),
                    false => exit.clone(),
                };
                copy.from = from;
                if changed || goes_on(exit, old) {
                    copy.to = leads(exit);
                }
                copies.push((place, copy));
            }
        }
        let mut now = exit.clone();
        if changed {
            now = renamed(exit, true, old, to);
            now.to = leads(exit);
        } else if exit.from == REST {
            if there && waits && way.others_on_old.contains(&REST) {
                copies.push((place, renamed(exit, true, old, to)));
            } else if there && waits {
                now = renamed(exit, true, old, to);
            }
        } else if there && own_of(exit.from).is_none() {
            if waits_for_new(exit, old, new) {
                // Its key went down on this way alone, and can't any more.
                news.gone.push(exit.id.clone());
                continue;
            }
            if !of_another {
                now = renamed(exit, waits, old, to);
            }
            if way.taken.contains(&place) && goes_on(exit, old) {
                now.to = leads(exit);
            }
        }
        exits.push(now);
    }
    let as_it_was = std::mem::replace(&mut workflow.exits, exits);
    for (circle, number) in &numbers {
        if let Some(name) = workflow.circle_names.get(circle).cloned() {
            workflow.circle_names.insert(*number, name);
        }
    }
    for (place, copy) in copies {
        add(workflow, &as_it_was[place], copy);
    }
}

/// Whether the walk follows `exit`: its event and its key read.
fn is_followed(exit: &Exit) -> bool {
    match exit.on {
        On::Press | On::Release | On::Time => {
            exit.keys.as_deref() == Some(crate::workflow::model::OTHER_KEY) || names(exit).is_some()
        }
        On::Command => true,
        On::Unknown(_) => false,
    }
}

/// Adds `copy`, a second one of `exit`, under an id of its own; it stands for
/// what that one does.
fn add(workflow: &mut Workflow, exit: &Exit, mut copy: Exit) {
    copy.id = fresh_id(workflow);
    let noted = noted_origins(workflow).unwrap_or_default();
    let origin = match noted.get(&exit.id) {
        // An end of its own is one again.
        Some(Origin::Ends(EndChoice::OfBox(_))) => {
            Some(Origin::Ends(EndChoice::OfBox(copy.id.clone())))
        }
        Some(Origin::Starts { binding_id }) if *binding_id == decide::own_binding(exit) => {
            Some(Origin::Starts {
                binding_id: decide::own_binding(&copy),
            })
        }
        Some(origin) => {
            let like = copy.extra.entry(LIKE.to_string());
            like.or_insert_with(|| exit.id.clone().into());
            Some(origin.clone())
        }
        None => None,
    };
    let origin = origin.and_then(|origin| serde_json::to_value(origin).ok());
    let notes = workflow.extra.get_mut(STANDS_FOR);
    if let (Some(origin), Some(notes)) = (origin, notes.and_then(|notes| notes.as_object_mut())) {
        notes.insert(copy.id.clone(), origin);
    }
    workflow.exits.push(copy);
}

#[cfg(test)]
mod tests;
