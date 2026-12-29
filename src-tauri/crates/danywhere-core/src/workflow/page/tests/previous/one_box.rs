//! Another key for one box, stored: what becomes of the lists of keys, of a
//! profile that follows the defaults and of the previous state, and the page's
//! two steps, the box and then "Change There Too", each taken back alone.

use super::*;
use crate::settings::AppSettings;
use crate::workflow::complete::testing;
use crate::workflow::page::KeyStays;
use crate::workflow::stored::ReplacedWorkflows;
use crate::workflow::templates::{Template, INSTRUCTION_FROM_REST};
use crate::workflow::view::END_NOT_ON_LINUX;
use crate::workflow::OTHER_KEY;

/// A key every system takes at rest.
const NEW: &str = "ctrl+f9";

/// Runs `check` as it is here and on Linux, which takes fewer keys, with the
/// coordinator deciding and with the rules.
fn both(check: impl Fn()) {
    let here = Some(platform()).filter(|here| *here != KeyPlatform::Linux);
    for system in here.into_iter().chain([KeyPlatform::Linux]) {
        crate::settings::on_system(system, || {
            testing::switched_off(&check);
            testing::switched_on(&check);
        });
    }
}

fn put(memory: &MemoryFile, scope: &Scope, exit: &EditableExit, keys: &str) -> WorkflowEdited {
    let change = json!({ "op": "change_key", "exits": [exit.id], "keys": keys });
    edited(memory, scope, change)
}

/// The press at rest that starts a recording by a tap, and the press of the
/// same key that ends it then.
fn start_and_end(memory: &MemoryFile, scope: &Scope) -> (EditableExit, EditableExit) {
    let (start, free) = tapped_start(memory, scope);
    let exits = page_of(memory, scope).exits.into_iter();
    let mut ends = exits.filter(|exit| exit.from == free && exit.on == "press");
    let end = ends.find(|exit| exit.keys == start.keys).unwrap();
    (start, end)
}

/// The press at rest that starts a recording by a tap, and the state the
/// recording then runs on in.
fn tapped_start(memory: &MemoryFile, scope: &Scope) -> (EditableExit, u32) {
    let exits = page_of(memory, scope).exits;
    let presses = exits
        .iter()
        .filter(|exit| exit.from == 0 && exit.on == "press");
    let mut tapped = presses.filter_map(|start| {
        let mut down = exits.iter().filter(|exit| exit.from == start.to);
        let up = down.find(|exit| exit.on == "release")?;
        (up.to != 0 && up.steps == json!([])).then(|| (start.clone(), up.to))
    });
    tapped.next().unwrap()
}

/// The combinations of the four lists of `scope`.
fn lists_of(memory: &MemoryFile, scope: &Scope) -> [Vec<String>; 4] {
    let settings: AppSettings = crate::settings::load(memory);
    let values = values_of(&settings, scope).unwrap();
    [
        values
            .start_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
        values
            .hold_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
        values
            .end_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
        values
            .instruction_keys
            .iter()
            .map(|one| one.shortcut.clone())
            .collect(),
    ]
}

/// How many boxes of `scope` are on `keys`.
fn on_key(memory: &MemoryFile, scope: &Scope, keys: &str) -> usize {
    let exits = page_of(memory, scope).exits.into_iter();
    exits
        .filter(|exit| exit.keys.as_deref() == Some(keys))
        .count()
}

/// A key that starts and ends has an entry in several lists, and an end
/// shortcut ends in several states: one box of it on another key is more than
/// the lists can say, so they stay and the workflow says it.
#[test]
fn one_box_of_a_key_others_are_on_leaves_every_list_as_it_was() {
    both(|| {
        let boxes = ["the start", "the end"];
        let each =
            [Scope::Defaults, profile_scope()].map(|scope| boxes.map(|one| (scope.clone(), one)));
        for (scope, which) in each.into_iter().flatten() {
            let memory = with_profile();
            let before = state_of(&memory);
            let (start, end) = start_and_end(&memory, &scope);
            let exit = if which == "the start" { start } else { end };
            let old = exit.keys.clone().unwrap();
            let lists = lists_of(&memory, &scope);
            let theirs = page_of(&memory, &Scope::Defaults);
            let had = on_key(&memory, &scope, &old);
            let done = put(&memory, &scope, &exit, NEW);
            assert_eq!(done.told, Told::Changed, "{which}: nothing went with it");
            let moved = done.stays.as_ref().unwrap().moved.len();
            assert_eq!(
                moved > 1,
                which == "the start",
                "{moved}: with its releases"
            );
            for memory in [&memory, &restarted(&memory)] {
                assert_eq!(lists_of(memory, &scope), lists);
                assert_eq!(on_key(memory, &scope, &old), had - moved, "{which}");
                assert!(on_key(memory, &scope, NEW) >= moved, "{which}");
                let page = page_of(memory, &scope);
                assert!(page.changed && page.runs);
                if scope == Scope::Defaults {
                    // Who follows the defaults has the box on the new key too.
                    assert_eq!(page_of(memory, &profile_scope()).exits, page.exits);
                    assert_follows(memory);
                } else {
                    // A change in the profile is its own.
                    assert_eq!(page_of(memory, &Scope::Defaults), theirs);
                    assert_eq!(lists_of(memory, &Scope::Defaults), lists);
                }
            }
            let again = restarted(&memory);
            brought_back(&again, &scope).unwrap();
            assert_eq!(on_key(&again, &scope, &old), had);
            edited(&memory, &scope, done.undo.unwrap());
            assert_eq!(state_of(&memory), before);
        }
    });
}

#[test]
fn the_box_and_then_there_too_are_two_steps_and_undo_takes_each_back() {
    both(|| {
        for scope in [Scope::Defaults, profile_scope()] {
            for which in ["the start", "the end"] {
                let memory = with_profile();
                let before = state_of(&memory);
                let (start, end) = start_and_end(&memory, &scope);
                let old = start.keys.clone().unwrap();
                // What renaming it everywhere leaves.
                let everywhere = with_profile();
                let rename = json!({ "op": "rename_key", "from": old, "to": NEW });
                edited(&everywhere, &scope, rename);

                let exit = if which == "the start" { &start } else { &end };
                let first = put(&memory, &scope, exit, NEW);
                let one_box = state_of(&memory);
                let KeyStays {
                    keys,
                    there_too,
                    exits,
                    moved,
                } = first.stays.unwrap();
                assert_eq!(keys, old, "{which}");
                assert!(!exits.contains(&exit.id), "{which}");
                assert!(moved.contains(&exit.id), "{which}");
                let second = edited(&memory, &scope, there_too);
                assert_eq!(second.stays, None, "{which}");
                assert_eq!(on_key(&memory, &scope, &old), 0, "{which}");
                let made = [&memory, &everywhere].map(|memory| page_of(memory, &scope));
                assert_eq!(made[0].exits, made[1].exits, "{which}");
                let made = [&memory, &everywhere].map(|memory| lists_of(memory, &scope));
                assert_eq!(made[0], made[1], "{which}");

                edited(&memory, &scope, second.undo.unwrap());
                let page = page_of(&memory, &scope);
                assert!(on_key(&memory, &scope, &old) > 0, "{which}");
                let as_the_box_left_it = MemoryFile::holding(one_box);
                assert_eq!(
                    page.exits,
                    page_of(&as_the_box_left_it, &scope).exits,
                    "{which}"
                );
                let lists = [&memory, &as_the_box_left_it].map(|memory| lists_of(memory, &scope));
                assert_eq!(lists[0], lists[1], "{which}");
                edited(&memory, &scope, first.undo.unwrap());
                assert_eq!(state_of(&memory), before, "{which}");
            }
        }
    });
}

#[test]
fn there_too_isnt_made_once_something_changed_since() {
    both(|| {
        let memory = with_profile();
        let (start, _) = start_and_end(&memory, &Scope::Defaults);
        let done = put(&memory, &Scope::Defaults, &start, NEW);
        hold_ms(&memory, &Scope::Defaults, 700);
        let before = state_of(&memory);
        let late = change(&memory, &Scope::Defaults, done.stays.unwrap().there_too);
        assert_eq!(late.unwrap_err(), "changed-since");
        assert_eq!(state_of(&memory), before);
    });
}

/// Where the key is on no other box, nothing is said of it.
#[test]
fn a_key_no_other_box_is_on_stays_nowhere() {
    both(|| {
        let memory = with_profile();
        let scope = Scope::Defaults;
        let added = json!({
            "op": "add_exit", "from": { "circle": 0 }, "on": "press", "keys": "ctrl+f7",
            "to": { "circle": press_end(&page_of(&memory, &scope)).from },
            "steps": [{ "do": "start_recording" }],
        });
        edited(&memory, &scope, added);
        let exits = page_of(&memory, &scope).exits;
        let one = exits
            .iter()
            .find(|exit| exit.keys.as_deref() == Some("ctrl+f7"));
        assert_eq!(put(&memory, &scope, one.unwrap(), NEW).stays, None);
    });
}

// ---- A profile with a workflow of its own ------------------------------------

/// An end shortcut of the defaults, which has one box alone where they hold
/// no key and know no instruction.
const ONE_BOX: &str = "ctrl+f1";

/// The profile, and the defaults with an end shortcut on [`ONE_BOX`] beside
/// the key tapped to start and to end.
fn with_one_box() -> MemoryFile {
    let memory = with_profile();
    end_in_the_list(&memory, &Scope::Defaults, "end_test", ONE_BOX);
    crate::settings::update(&memory, |settings| {
        for list in ["hold_keys", "instruction_keys"] {
            crate::profile_layers::set_value(settings, &Scope::Defaults, list, json!([]))?;
        }
        Ok(())
    })
    .unwrap();
    memory
}

/// The same where the profile has a workflow of its own, with that key too.
fn with_an_own_workflow() -> MemoryFile {
    let memory = with_one_box();
    hold_ms(&memory, &profile_scope(), 700);
    memory
}

/// What the page is told before it makes `change` in `scope`.
fn asked_before(memory: &MemoryFile, scope: &Scope, change: &Value) -> ReplacedWorkflows {
    let kept = crate::settings::kept_workflows(memory);
    let planned = PlannedChange::EditWorkflow {
        scope: scope.clone(),
        edit: change.clone(),
    };
    let settings = crate::settings::load(memory);
    replaced_by(&settings, kept.as_ref(), &[planned], platform())
}

/// The profiles the page names before it makes `change` in `scope`.
fn named_before(memory: &MemoryFile, scope: &Scope, change: &Value) -> Vec<String> {
    asked_before(memory, scope, change).keys
}

/// A step of the page in the defaults, with what takes it back: the change's
/// own undo, or, where a profile was named, the layers as they were
/// (`bringsBack` in `workflowGuardStore.ts`).
struct Step {
    stays: Option<KeyStays>,
    undo: Result<Value, Value>,
}

impl Step {
    /// Made by the page itself, which on Linux refuses an end nobody would
    /// hear.
    fn made(memory: &MemoryFile, change: Value) -> Result<Self, String> {
        let asked = asked_before(memory, &Scope::Defaults, &change);
        let mut done = None;
        crate::settings::update(memory, |settings| {
            done = Some(edit(settings, &Scope::Defaults, &change, platform())?);
            Ok(())
        })?;
        let done = done.unwrap();
        let undo = match asked.keys.is_empty() {
            true => Ok(done.undo.unwrap()),
            false => Err(asked.undo),
        };
        Ok(Self {
            stays: done.stays,
            undo,
        })
    }

    fn undone(self, memory: &MemoryFile) {
        match self.undo {
            Ok(undo) => {
                // Taking a step back asks nothing.
                assert!(named_before(memory, &Scope::Defaults, &undo).is_empty());
                edited(memory, &Scope::Defaults, undo);
            }
            Err(layers) => taken_back(memory, &layers),
        }
    }
}

/// The page's steps that put `exit` on [`NEW`], each made by `make`: the box,
/// then "Change There Too"; that at once where Linux refuses the box alone.
fn steps(exit: &EditableExit, mut make: impl FnMut(Value) -> Result<Step, String>) -> Vec<Step> {
    let alone = json!({ "op": "change_key", "exits": [exit.id], "keys": NEW });
    let (first, there_too) = match make(alone) {
        Ok(mut first) => {
            let there_too = first.stays.take().map(|stays| stays.there_too);
            (Some(first), there_too)
        }
        Err(refused) => {
            assert!(refused.starts_with(END_NOT_ON_LINUX), "{refused}");
            let all = json!({ "op": "rename_key", "from": exit.keys, "to": NEW });
            (None, Some(all))
        }
    };
    let second = there_too.and_then(|all| make(all).ok());
    first.into_iter().chain(second).collect()
}

/// The first and the last press of each key of `memory`'s defaults.
fn presses(memory: &MemoryFile) -> Vec<EditableExit> {
    let exits = page_of(memory, &Scope::Defaults).exits;
    let of_a_key =
        |exit: &&EditableExit| exit.on == "press" && exit.keys.as_deref() != Some(OTHER_KEY);
    let presses: Vec<&EditableExit> = exits.iter().filter(of_a_key).collect();
    let is_an_end = |at: usize| {
        let others =
            |mut of: std::slice::Iter<&EditableExit>| of.any(|e| e.keys == presses[at].keys);
        !others(presses[..at].iter()) || !others(presses[at + 1..].iter())
    };
    let some = (0..presses.len()).filter(|at| is_an_end(*at));
    some.map(|at| presses[at].clone()).collect()
}

/// A profile's own workflow gets a key of the defaults with the lists it
/// shares with them, as it always did; the page names it before.
#[test]
fn a_profile_whose_own_workflow_takes_a_key_along_is_named_before_it_does() {
    both(|| {
        // At the box, and there too: how often it went along, and didn't.
        let mut went = [[0, 0], [0, 0]];
        let on_linux = platform() == KeyPlatform::Linux;
        for exit in presses(&with_an_own_workflow()) {
            let memory = with_an_own_workflow();
            let old = exit.keys.clone().unwrap();
            let as_it_was = state_of(&memory);
            let made = steps(&exit, |change| {
                let step = usize::from(change["op"] != "change_key");
                let theirs = page_of(&memory, &profile_scope()).exits;
                let named = named_before(&memory, &Scope::Defaults, &change);
                let made = Step::made(&memory, change);
                assert!(made.is_ok() || on_linux, "{old}, {step}");
                let goes = page_of(&memory, &profile_scope()).exits != theirs;
                assert_eq!(named, vec![PROFILE; usize::from(goes)], "{old}, {step}");
                went[step][usize::from(!goes)] += usize::from(made.is_ok());
                made
            });
            for step in made.into_iter().rev() {
                step.undone(&memory);
            }
            assert_eq!(state_of(&memory), as_it_was, "{old}");
        }
        let alone = went[0].iter().all(|n| *n > 0);
        assert!((alone || on_linux) && went[1][0] > 0, "{went:?}");
    });
}

/// A box the person gave the new key in the profile before keeps it once the
/// change of the defaults is taken back.
#[test]
fn undone_a_key_the_profile_had_elsewhere_already_stays_there() {
    both(|| {
        let mut went = 0;
        let exits = page_of(&with_one_box(), &profile_scope()).exits;
        for own in exits.iter().filter(|exit| exit.on == "press") {
            let memory = with_one_box();
            let put = json!({ "op": "change_key", "exits": [own.id], "keys": NEW });
            if change(&memory, &profile_scope(), put).is_err() {
                continue;
            }
            let as_it_was = state_of(&memory);
            let theirs = page_of(&memory, &profile_scope()).exits;
            for exit in presses(&memory) {
                let made = steps(&exit, |change| Step::made(&memory, change));
                went += usize::from(page_of(&memory, &profile_scope()).exits != theirs);
                for step in made.into_iter().rev() {
                    step.undone(&memory);
                }
                let boxes = format!("{:?} at {}, then {:?}", own.keys, own.from, exit.keys);
                assert_eq!(state_of(&memory), as_it_was, "{boxes}");
            }
        }
        assert!(went > 0);
    });
}

#[test]
fn no_profile_is_named_that_follows_the_defaults_or_whose_box_it_is() {
    both(|| {
        let change = |memory: &MemoryFile, scope: &Scope| {
            let exits = page_of(memory, scope).exits.into_iter();
            let mut on_it = exits.filter(|exit| exit.keys.as_deref() == Some(ONE_BOX));
            let exit = on_it.next().unwrap().id;
            json!({ "op": "change_key", "exits": [exit], "keys": NEW })
        };
        let follows = with_one_box();
        let edit = change(&follows, &Scope::Defaults);
        assert!(named_before(&follows, &Scope::Defaults, &edit).is_empty());
        let own = with_an_own_workflow();
        let edit = change(&own, &profile_scope());
        assert!(named_before(&own, &profile_scope(), &edit).is_empty());
    });
}

/// The page offers "Change There Too" only where nothing speaks against it.
#[test]
fn what_there_too_would_be_refused_with_is_known_beforehand() {
    both(|| {
        let (mut taken, mut refused) = (0, 0);
        // One with another start, on ⌃⇧I.
        let with_two_starts = || {
            let memory = with_profile();
            crate::settings::update(&memory, |settings| {
                let template = Template::OneKeyAsSpoken;
                apply_template(settings, &Scope::Defaults, template, platform()).map(|_| ())
            })
            .unwrap();
            memory
        };
        for exit in presses(&with_two_starts()) {
            for keys in [NEW, INSTRUCTION_FROM_REST] {
                let memory = with_two_starts();
                let box_alone = json!({ "op": "change_key", "exits": [exit.id], "keys": keys });
                let Ok(done) = change(&memory, &Scope::Defaults, box_alone) else {
                    continue;
                };
                let Some(KeyStays { there_too, .. }) = done.stays else {
                    continue;
                };
                let settings = crate::settings::load(&memory);
                let before = state_of(&memory);
                let said = refusal(&settings, &Scope::Defaults, &there_too, platform());
                assert_eq!(state_of(&memory), before, "asking changes nothing");
                let made = crate::settings::update(&memory, |settings| {
                    edit(settings, &Scope::Defaults, &there_too, platform()).map(|_| ())
                });
                assert_eq!(said, made.err(), "{:?} on {keys}", exit.keys);
                match said {
                    None => taken += 1,
                    Some(_) => refused += 1,
                }
            }
        }
        assert!(taken > 0 && refused > 0, "{taken} taken, {refused} refused");
    });
}
