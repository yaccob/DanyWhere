//! The numbers of a workflow's circles, by which its exits, its names and its
//! mark ([`COMPLETE`]) refer to them, and which the picture, the overlay and
//! the tray call them.
//!
//! - The factory's workflow is numbered as its picture is read: from rest,
//!   which stays 0, column by column to the right, each from top to bottom
//!   ([`in_reading_order`]). Only the drawer knows where a circle stands, so
//!   `factory-numbers.json` holds what comes of it, and
//!   `src/lib/workflowDiagram/readingOrder.test.ts` draws the pictures and
//!   says the file's lists wherever they aren't the ones read there, and
//!   which two states stand the other way round. The picture is that of the
//!   complete workflow; the older form ([`super::complete::whole`]) has the
//!   same numbers, so nothing changes its own on the way back. The circles
//!   that wait for a release stand last, so none is missing there.
//! - Any other keeps the numbers it has. Where its lists make it anew, a
//!   circle that is still there keeps its number and a new one gets the next
//!   free one ([`numbered_like`]), as a change on the page does. So which
//!   numbers a workflow of the lists has is no part of what they say
//!   ([`same_but_for_numbers`]).
//! - Which number a state of the picture has where its circle is drawn more
//!   than once, [`drawn`] says.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::OnceLock;

use serde_json::Value;

use super::complete::{circles_of, complete, COMPLETE};
use super::from_lists::from_lists;
use super::keys::normalized;
use super::model::{Exit, Workflow, REST};
use crate::append_text::KeyPlatform;
use crate::profiles::default_values;
use crate::settings::{get_default_settings_for, KeyboardImplementation, SystemFacts};

/// The factory's workflow of one system with one keyboard library, as its
/// lists make it, before it is numbered as its picture is read.
struct Factory {
    platform: KeyPlatform,
    library: KeyboardImplementation,
    exits: Vec<Exit>,
    /// The exits in their file form, as the file of an earlier version has
    /// them: older and complete.
    stored: [Value; 2],
}

fn factories() -> &'static [Factory] {
    static FACTORIES: OnceLock<Vec<Factory>> = OnceLock::new();
    FACTORIES.get_or_init(|| {
        let systems = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
        let libraries = [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ];
        let mut factories = Vec::new();
        for platform in systems {
            let facts = SystemFacts {
                platform: Some(platform),
                ..SystemFacts::default()
            };
            let values = default_values(&get_default_settings_for(&facts));
            for library in libraries {
                let made = from_lists(&values, 0, platform, library).workflow;
                let file = |workflow: &Workflow| workflow.to_json()["exits"].take();
                factories.push(Factory {
                    platform,
                    library,
                    stored: [file(&made), file(&complete(&made))],
                    exits: made.exits,
                });
            }
        }
        factories
    })
}

/// Whether `made`, which the lists make on `platform` with `library`
/// ([`from_lists`]), is the factory's workflow, whatever its hold time.
pub(super) fn is_factory(
    made: &Workflow,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    let mut factories = factories().iter();
    factories.any(|factory| {
        (factory.platform, factory.library) == (platform, library) && factory.exits == made.exits
    })
}

/// Whether `stored`, which the lists say all of, is the factory's workflow
/// with the numbers it had before it was numbered as its picture is read.
pub(super) fn is_factory_of_before(stored: &Value) -> bool {
    let exits = stored.get("exits");
    let mut before = factories().iter().flat_map(|factory| &factory.stored);
    before.any(|before| exits == Some(before))
}

/// `factory-numbers.json`: by system and library the circles of the factory's
/// complete workflow as [`from_lists`] and [`complete`] number them, in the
/// order its picture is read, without rest.
fn read_as() -> &'static HashMap<String, Vec<u32>> {
    static READ: OnceLock<HashMap<String, Vec<u32>>> = OnceLock::new();
    READ.get_or_init(|| {
        serde_json::from_str(include_str!("factory-numbers.json"))
            .expect("the file is part of the program, and a test reads it")
    })
}

/// The name one picture of the factory's workflow has in
/// `factory-numbers.json`.
fn picture(platform: KeyPlatform, library: KeyboardImplementation) -> String {
    let system = match platform {
        KeyPlatform::Macos => "macos",
        KeyPlatform::Windows => "windows",
        KeyPlatform::Linux => "linux",
    };
    let library = match library {
        KeyboardImplementation::HandyKeys => "handy_keys",
        KeyboardImplementation::Tauri => "tauri",
        KeyboardImplementation::None => "none",
    };
    format!("{system}-{library}")
}

/// `workflow`, the factory's ([`is_factory`]), complete or not, numbered as
/// the picture of the complete one is read.
pub(super) fn in_reading_order(
    workflow: &Workflow,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Workflow {
    let picture = picture(platform, library);
    let read = read_as().get(&picture).into_iter().flatten();
    renumbered(workflow, &read.copied().zip(1..).collect())
}

/// `workflow` with the circles named in `numbers` under the numbers it gives
/// them, the others under their own.
fn renumbered(workflow: &Workflow, numbers: &BTreeMap<u32, u32>) -> Workflow {
    let of = |circle: u32| numbers.get(&circle).copied().unwrap_or(circle);
    let mut workflow = workflow.clone();
    for exit in &mut workflow.exits {
        (exit.from, exit.to) = (of(exit.from), of(exit.to));
    }
    let names = std::mem::take(&mut workflow.circle_names).into_iter();
    workflow.circle_names = names.map(|(circle, name)| (of(circle), name)).collect();
    if let Some(mark) = workflow.extra.get_mut(COMPLETE) {
        if let Some(circles) = circles_of(mark) {
            let circles: BTreeSet<u32> = circles.into_iter().map(of).collect();
            *mark = circles.into_iter().map(Value::from).collect();
        }
    }
    workflow
}

/// Whether `a` and `b` are the same exit by exit but for the numbers of their
/// circles.
pub(crate) fn same_but_for_numbers(a: &Workflow, b: &Workflow) -> bool {
    if a.exits.len() != b.exits.len() {
        return false;
    }
    let mut numbers = BTreeMap::from([(REST, REST)]);
    let mut taken = BTreeSet::from([REST]);
    for (is, other) in a.exits.iter().zip(&b.exits) {
        for (circle, number) in [(is.from, other.from), (is.to, other.to)] {
            match numbers.get(&circle) {
                Some(known) if *known == number => {}
                None if taken.insert(number) => {
                    numbers.insert(circle, number);
                }
                _ => return false,
            }
        }
    }
    let of = |workflow: &Workflow, numbers| {
        let mut workflow = renumbered(workflow, numbers);
        workflow.extra.remove(drawn::DRAWN);
        workflow
    };
    of(a, &numbers) == of(b, &BTreeMap::new())
}

/// `made`, what the lists make now, with the numbers of `was`, the workflow
/// before them: a circle the same keys lead to, or those that do now what
/// others did, keeps its number; one that is new gets the next that is free.
pub(super) fn numbered_like(made: &Workflow, was: &Workflow) -> Workflow {
    let mut numbers = BTreeMap::from([(REST, REST)]);
    let mut taken = BTreeSet::from([REST]);
    // The keys that do now what others did, each with that other one.
    let mut instead: HashMap<Vec<String>, Vec<String>> = HashMap::new();
    let mut open = VecDeque::from([REST]);
    while let Some(circle) = open.pop_front() {
        let there = numbers[&circle];
        for (exit, before) in pairs(made, circle, was, there, &instead) {
            if key_of(exit) != key_of(before) {
                let before = key_of(before);
                instead.entry(key_of(exit)).or_insert(before);
            }
            let known = numbers.contains_key(&exit.to) || before.to == REST;
            if !known && taken.insert(before.to) {
                numbers.insert(exit.to, before.to);
                open.push_back(exit.to);
            }
        }
    }
    let shown = drawn::beside_circles(was);
    let mut free = was.free_circles().filter(|circle| !shown.contains(circle));
    let circles: BTreeSet<u32> = made.circle_numbers().into_iter().collect();
    for circle in circles {
        if let std::collections::btree_map::Entry::Vacant(new) = numbers.entry(circle) {
            new.insert(free.next().unwrap_or(circle));
        }
    }
    renumbered(made, &numbers)
}

fn key_of(exit: &Exit) -> Vec<String> {
    exit.keys_as(normalized)
}

/// Whether an exit is, in some way, one of before.
type Alike<'a> = dyn Fn(&Exit, &Exit) -> bool + 'a;

/// The exits of `circle` in `made`, each with the one of `there` in `was` it
/// is: by its event and key, by the key it took the place of (`instead`),
/// then by what it does.
fn pairs<'a>(
    made: &'a Workflow,
    circle: u32,
    was: &'a Workflow,
    there: u32,
    instead: &HashMap<Vec<String>, Vec<String>>,
) -> Vec<(&'a Exit, &'a Exit)> {
    let stays = |exit: &Exit| exit.to == exit.from;
    let leads_alike = |a: &Exit, b: &Exit| stays(a) == stays(b) && (a.to == REST) == (b.to == REST);
    let took_its_place = |a: &Exit, b: &Exit| instead.get(&key_of(a)) == Some(&key_of(b));
    let ways: [&Alike; 3] = [&|a, b| key_of(a) == key_of(b), &took_its_place, &|a, b| {
        leads_alike(a, b) && a.steps == b.steps
    }];
    let mut open: Vec<&Exit> = made.exits_from(circle).collect();
    let mut left: Vec<&Exit> = was.exits_from(there).collect();
    let mut pairs = Vec::new();
    for way in ways {
        open.retain(|exit| {
            let same = left
                .iter()
                .position(|before| before.on == exit.on && way(exit, before));
            let Some(same) = same else { return true };
            pairs.push((*exit, left.remove(same)));
            false
        });
    }
    pairs
}

pub mod drawn;

#[cfg(test)]
mod tests;
