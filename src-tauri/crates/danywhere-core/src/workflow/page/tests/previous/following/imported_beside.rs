//! Imports of a profile beside the profile itself, while the defaults
//! change, changes of them are undone in the order the page undoes them and
//! a state before is brought back: after every step each import does what
//! the profile does.

use super::imported_between::{does_otherwise, imported};
use super::sequences::Random;
use super::undone_in_defaults::{
    any_change, held, made, one_end_unchecked, scope_of, three_profiles,
    three_profiles_by_the_lists, undone, OTHER, THIRD,
};
use super::*;

const BASE: i64 = 1_795_400_000_000;

#[derive(Debug, Default)]
struct Done {
    imports: usize,
    changes: usize,
    undos: usize,
    refused: usize,
    restored: usize,
}

/// An import, or an undo the page offers, with the step it came at.
type At<T> = (usize, T);

fn sequence(seed: u64, steps: usize, done: &mut Done) -> Option<String> {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x51);
    let memory = three_profiles();
    let from = random.of(&[PROFILE, OTHER, THIRD]);
    let mut log = vec![format!("seed {seed}: {from}")];
    for nr in 0..random.below(4) {
        let settings = crate::settings::load(&memory);
        let change = any_change(&mut random, &settings, from, 2000 + nr);
        if made(&memory, change.clone()).is_ok() {
            log.push(format!("{change:?}"));
        }
    }
    let mut twins: Vec<At<String>> = Vec::new();
    let mut undos: Vec<At<Value>> = Vec::new();
    for nr in 0..steps {
        match random.below(6) {
            0 if twins.len() < 3 => {
                // Also an import of an import.
                let of = random.below(twins.len() + 1);
                let of = of.checked_sub(1).map_or(from, |nr| twins[nr].1.as_str());
                let twin = imported(&memory, of, BASE + nr as i64, &format!("{log:#?}"));
                log.push(format!("{of} imported as {twin}"));
                twins.push((nr, twin));
                done.imports += 1;
            }
            1 | 2 if !undos.is_empty() => {
                let (at, undo) = undos.pop().unwrap();
                match undone(&memory, &Scope::Defaults, &undo) {
                    Ok(()) => {
                        log.push(format!("undone what came at step {at}"));
                        done.undos += 1;
                        // It brings back in the profile a workflow a person
                        // had changed, which a file written since doesn't
                        // have.
                        let mut layers = undo.as_array().into_iter().flatten();
                        if layers.any(|undo| undo["layer"] == json!(from)) {
                            twins.retain(|(came, _)| *came < at);
                        }
                    }
                    Err(code) => {
                        assert_eq!(code, crate::workflow::stored::since::CHANGED_SINCE);
                        done.refused += 1;
                        undos.clear();
                        let since = twins.iter().filter(|(came, _)| *came > at).count();
                        // Nothing but the undone changes and imports came
                        // since: an import is no reason to turn it down.
                        let what = format!("turned down, {since} imports since step {at}");
                        log.push(what.clone());
                        if since > 0 {
                            return Some(format!("{what}: {log:#?}"));
                        }
                    }
                }
            }
            3 if offered(&memory, &Scope::Defaults).is_some() => {
                brought_back(&memory, &Scope::Defaults).unwrap();
                log.push("the state before of the defaults".to_string());
                done.restored += 1;
                undos.clear();
            }
            _ => {
                let settings = crate::settings::load(&memory);
                let change = any_change(&mut random, &settings, "default", nr);
                match made(&memory, change.clone()) {
                    Ok(undo) => {
                        log.push(format!(
                            "step {nr}: {change:?} in {:?}",
                            scope_of("default")
                        ));
                        done.changes += 1;
                        match undo {
                            Some(undo) => undos.push((nr, undo)),
                            None => undos.clear(),
                        }
                    }
                    Err(_) => continue,
                }
            }
        }
        let all = held(&memory);
        for (_, twin) in &twins {
            if let Some(one) = does_otherwise(&all, from, twin).first() {
                return Some(format!("{one} in {twin}: {log:#?}"));
            }
        }
    }
    None
}

#[test]
fn every_import_goes_on_doing_what_the_profile_does_whatever_becomes_of_the_defaults() {
    let mut done = Done::default();
    let mut found: Vec<String> = Vec::new();
    for seed in 1..=20 {
        found.extend(sequence(seed, 12, &mut done));
    }
    found.sort_by_key(String::len);
    let shown = found[..found.len().min(4)].join("\n");
    assert!(
        found.is_empty(),
        "{} of 20 sequences, {done:?}:\n{shown}",
        found.len()
    );
    assert!(
        done.imports > 20 && done.undos > 15 && done.restored > 2,
        "{done:?}"
    );
}

/// A box changed in the profile keeps in its import which end it was, so what
/// the settings say afterwards reaches or passes both alike.
#[test]
fn a_changed_box_follows_the_settings_in_an_import_as_in_the_profile() {
    let memory = three_profiles_by_the_lists();
    one_end_unchecked(&memory, &scope_of(OTHER));
    let twin = imported(&memory, OTHER, BASE, "a box changed");
    let apart = |memory: &MemoryFile| does_otherwise(&held(memory), OTHER, &twin);
    assert_eq!(apart(&memory), Vec::<String>::new());
    end_in_the_list(&memory, &Scope::Defaults, "end_1800000000005", "f11");
    assert_eq!(apart(&memory), Vec::<String>::new());
}

/// The same changes made in the profile and in its import, the defaults
/// changed between them, each of them undone: both undos come through or
/// both are turned down, and both profiles do the same afterwards.
#[test]
fn an_undo_in_an_import_ends_as_the_same_one_in_the_profile() {
    let (mut undos, mut refused) = (0, 0);
    let mut found: Vec<String> = Vec::new();
    for seed in 1..=20_u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x77);
        let memory = three_profiles();
        let from = random.of(&[PROFILE, OTHER, THIRD]);
        let mut log = vec![format!("seed {seed}: {from}")];
        for nr in 0..random.below(3) {
            let settings = crate::settings::load(&memory);
            let change = any_change(&mut random, &settings, from, 2000 + nr);
            if made(&memory, change.clone()).is_ok() {
                log.push(format!("{change:?}"));
            }
        }
        let twin = imported(&memory, from, BASE, &format!("{log:#?}"));
        for nr in 0..4 {
            let settings = crate::settings::load(&memory);
            let state = random.0;
            let change = any_change(&mut random, &settings, from, 10 + nr);
            let same = any_change(&mut Random(state), &settings, &twin, 10 + nr);
            log.push(format!("{change:?}"));
            let (one, other) = (made(&memory, change), made(&memory, same));
            if one.is_ok() != other.is_ok() {
                found.push(format!("made {one:?} but {other:?}: {log:#?}"));
                break;
            }
            let (Ok(Some(one)), Ok(Some(other))) = (one, other) else {
                continue;
            };
            for nr in 0..random.below(3) {
                let settings = crate::settings::load(&memory);
                let change = any_change(&mut random, &settings, "default", 100 + nr);
                if made(&memory, change.clone()).is_ok() {
                    log.push(format!("{change:?}"));
                }
            }
            let one = undone(&memory, &scope_of(from), &one);
            let other = undone(&memory, &scope_of(&twin), &other);
            log.push(format!("undone: {one:?}, {other:?}"));
            undos += usize::from(one.is_ok());
            refused += usize::from(one.is_err());
            let all = held(&memory);
            let apart = does_otherwise(&all, from, &twin);
            if one != other || !apart.is_empty() {
                found.push(format!("{apart:?}: {log:#?}"));
                break;
            }
        }
    }
    found.sort_by_key(String::len);
    let shown = found[..found.len().min(2)].join("\n");
    assert!(
        found.is_empty(),
        "{} of 20 sequences, {undos} undone, {refused} turned down:\n{shown}",
        found.len()
    );
    assert!(
        undos > 20 && refused > 0,
        "{undos} undone, {refused} turned down"
    );
}
