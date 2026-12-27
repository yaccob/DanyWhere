//! Values taken and taken back beside profiles with workflows of their own,
//! which note something as their own when the defaults change
//! (`workflow/stored/noted_own.rs`): whatever the settings are, taking a
//! value, a page's or a whole profile's, or making one the default, and
//! taking that back leaves every profile exactly what it held before.

use super::*;
use crate::profile_layers::reset_or_name;
use crate::profiles::deleted::{delete_to_undo, restore};
use crate::profiles::switch_to;
use std::collections::BTreeMap;

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % end
    }
}

/// The shortcut one of `list` comes with here, on every system, as its list,
/// id and entry: Linux refuses a start shortcut without an end shortcut of
/// exactly its combination (`start_keys::still_starts`), and an instruction
/// shortcut without a start or hold shortcut of it
/// (`instruction_keys::check_instruction_keys`).
fn comes_with(list: &str, which: usize, shortcut: &str) -> Option<(&'static str, String, Value)> {
    let (other, id) = match list {
        "start_keys" => ("end_keys", format!("end_of_{which}")),
        "instruction_keys" => ("hold_keys", format!("hold_of_{which}")),
        _ => return None,
    };
    let entry = json!({ "id": id, "name": "", "shortcut": shortcut });
    Some((other, id, entry))
}

/// One change a person makes; a refused one changes nothing.
fn change_something(memory: &MemoryFile, random: &mut Random) -> String {
    let scope = [Scope::Defaults, work(), profile(HOME)][random.below(3)].clone();
    let (kind, which) = (random.below(9), random.below(3));
    let list = BESIDE[random.below(4)];
    let there = ids_in(&now(memory), &scope, list);
    let made = settings::update(memory, |s| match kind {
        0 | 1 => set_value(s, &scope, "word_list_llm_check", json!(which == 0)),
        2 => {
            let mode = ["never", "with_instruction_key", "always"][which];
            set_value(s, &scope, "post_process_mode", json!(mode))
        }
        3 | 4 => {
            let id = format!("own_{which}");
            let shortcut = format!("f{}", 5 + random.below(8));
            let mut entry = json!({ "id": id, "shortcut": shortcut });
            if list == "end_keys" {
                entry["name"] = json!("");
            }
            if let Some((other, id, entry)) = comes_with(list, which, &shortcut) {
                set_entry(s, &scope, other, &id, entry)?;
            }
            set_entry(s, &scope, list, &id, entry)
        }
        5 | 6 => match there.get(which) {
            Some(id) => remove_entry(s, &scope, list, id),
            None => Err("nothing there".to_string()),
        },
        _ => {
            let edit = json!({ "op": "set_hold_ms", "ms": 400 + 10 * which });
            crate::workflow::page::edit(s, &scope, &edit, system_platform()).map(|_| ())
        }
    });
    format!("{scope:?} {kind} {which} {list} {}", made.is_ok())
}

fn ids_in(settings: &AppSettings, scope: &Scope, list: &str) -> Vec<String> {
    let layers = layers(settings);
    let layer = layers.iter().find(|layer| layer.scope == *scope).unwrap();
    layer.ids(list, list_key(LIST_FIELDS, list).unwrap())
}

/// `stored` without the checksums of the lists the workflows were settled
/// beside: every change of the defaults may note one, and it says nothing a
/// profile holds.
fn without_checksums(mut stored: Value) -> Value {
    let mut strip = |place: String| {
        if let Some(Value::Object(note)) = stored.pointer_mut(&place) {
            note.remove("lists");
        }
    };
    strip("/default_values/workflow/from_lists".to_string());
    for index in 0..2 {
        strip(format!("/profiles/{index}/values/workflow/from_lists"));
    }
    stored
}

/// What a person does between a change and its "Undo", taken back after it.
#[derive(Debug, Clone, Copy)]
enum Between {
    Nothing,
    /// A dictation, saved or still under way: of the settings it writes only
    /// what it told once ([`dictated`]).
    Dictated,
    /// The other profile in use, whose values the next dictation takes.
    InUse(&'static str),
    /// A profile deleted, and back before the value.
    Deleted(&'static str),
    /// A profile deleted, and back only after the value.
    DeletedLonger(&'static str),
}

/// What a dictation writes into the settings: that post-processing isn't set
/// up, and that a hold shortcut was let go of too soon, were said.
fn dictated(settings: &mut AppSettings) {
    crate::not_set_up_notice::note_told(settings);
    crate::key_hints::tell_too_short(settings, true);
}

/// Whether `change` took something; then it is taken back after `between`.
#[track_caller]
fn back_exactly(memory: &MemoryFile, change: Change, between: Between, what: &str) -> bool {
    let mut before = (memory.stored().unwrap(), previous_states(memory));
    let Ok((was, is)) = settings::update(memory, change) else {
        return false;
    };
    let taken = TakenValues::between(&was, &is, &[], system_platform());
    let undone = |memory: &MemoryFile| {
        undo(memory, &taken).unwrap_or_else(|why| panic!("{what}, {between:?}: {why}"));
    };
    let in_use = was.active_profile_id.clone();
    let mut deleted = None;
    if let Between::Deleted(id) | Between::DeletedLonger(id) = between {
        make(memory, |s| {
            deleted = Some(delete_to_undo(s, id, false, &[])?);
            Ok(())
        });
    }
    match between {
        Between::Nothing => undone(memory),
        Between::Dictated => {
            make(memory, |s| {
                dictated(s);
                Ok(())
            });
            undone(memory);
            // What it told stays told.
            let mut told = was;
            dictated(&mut told);
            before.0["not_set_up_told"] = json!(told.not_set_up_told);
            before.0["too_short_hold_told"] = json!(told.too_short_hold_told);
        }
        Between::InUse(id) => {
            make(memory, |s| switch_to(s, id, false).map(|_| ()));
            undone(memory);
            make(memory, |s| switch_to(s, &in_use, false).map(|_| ()));
        }
        Between::Deleted(_) => {
            make(memory, |s| {
                restore(s, deleted.as_ref().unwrap(), false);
                Ok(())
            });
            undone(memory);
        }
        Between::DeletedLonger(_) => {
            undone(memory);
            let deleted = deleted.as_mut().unwrap();
            deleted.taken = vec![taken.clone()];
            make(memory, |s| {
                restore(s, deleted, false);
                Ok(())
            });
        }
    }
    let left = first_difference(
        &without_checksums(memory.stored().unwrap()),
        &without_checksums(before.0),
        String::new(),
    );
    assert_eq!(left, None, "{what}, {between:?}");
    // The states kept of a deleted profile come back with the store's own
    // step (`delete_stored`), not here.
    if matches!(
        between,
        Between::Nothing | Between::Dictated | Between::InUse(_)
    ) {
        assert!(
            previous_states(memory) == before.1,
            "other states before: {what}, {between:?}"
        );
    }
    !taken.is_empty()
}

/// Two of the ways to take a value a workflow is made from out of a profile,
/// each taken back after `between`. All 28 of them at each step, 40 seeds
/// long, take minutes.
#[track_caller]
fn some_ways(
    memory: &MemoryFile,
    between: Between,
    said: &[String],
    random: &mut Random,
    taken: &mut BTreeMap<String, u32>,
) {
    let chosen = [random.below(28), random.below(28)];
    let mut way_now = 0;
    let mut check = |way: String, id: &str, change: Change| {
        way_now += 1;
        if !chosen.contains(&(way_now - 1)) {
            return;
        }
        let what = format!("{way} of {id} after {said:#?}");
        *taken.entry(way).or_default() += u32::from(back_exactly(memory, change, between, &what));
    };
    let page = BESIDE.map(String::from);
    for id in [WORK, HOME] {
        check("the page".into(), id, &|s| {
            reset_or_name(s, id, Some(&page)).map_err(|refused| refused.reason)
        });
        check("the whole profile".into(), id, &|s| reset_profile(s, id));
        for field in BESIDE {
            check(field.into(), id, &|s| {
                reset_values(s, id, &[field.to_string()])
            });
            check(format!("{field} as the default"), id, &|s| {
                adopt_as_default(s, id, field)
            });
        }
    }
}

/// The profiles hold `field` another way than the defaults, both the same.
fn both_hold(memory: &MemoryFile, field: &str) {
    let (theirs, own) = match field {
        "word_list_llm_check" => (json!(true), json!(false)),
        "post_process_mode" => (json!("always"), json!("never")),
        // A shortcut of the defaults both have switched off.
        list => {
            let mut entry = json!({ "id": "own_0", "shortcut": "f9" });
            if list == "end_keys" {
                entry["name"] = json!("");
            }
            if let Some((other, id, entry)) = comes_with(list, 0, "f9") {
                put_entry(memory, &Scope::Defaults, other, &id, entry);
            }
            put_entry(memory, &Scope::Defaults, list, "own_0", entry);
            for scope in [work(), profile(HOME)] {
                make(memory, |s| remove_entry(s, &scope, list, "own_0"));
            }
            return;
        }
    };
    set(memory, &Scope::Defaults, field, theirs);
    set(memory, &work(), field, own.clone());
    set(memory, &profile(HOME), field, own);
}

#[test]
fn a_value_one_of_two_profiles_made_the_default_leaves_the_other_nothing() {
    for field in BESIDE {
        let memory = stored();
        both_hold(&memory, field);
        for between in [
            Between::Nothing,
            Between::Dictated,
            Between::InUse(HOME),
            Between::Deleted(WORK),
            Between::Deleted(HOME),
            Between::DeletedLonger(WORK),
            Between::DeletedLonger(HOME),
        ] {
            let change: Change = &|s| adopt_as_default(s, WORK, field);
            assert!(back_exactly(&memory, change, between, field), "{field}");
        }
    }
}

#[test]
fn what_is_taken_back_leaves_no_profile_anything_it_did_not_have() {
    let mut taken = BTreeMap::new();
    for seed in 0..6 {
        let mut random = Random(seed);
        let memory = stored();
        let mut said = Vec::new();
        for _ in 0..8 {
            said.push(change_something(&memory, &mut random));
            some_ways(&memory, Between::Nothing, &said, &mut random, &mut taken);
        }
    }
    assert!(taken.values().sum::<u32>() > 15, "{taken:?}");
}

#[test]
fn a_dictation_or_a_profile_put_in_use_or_deleted_meanwhile_changes_nothing_of_that() {
    let mut taken = BTreeMap::new();
    for seed in 0..24 {
        let mut random = Random(1000 + seed);
        let memory = stored();
        let in_use = [DEFAULT_PROFILE_ID, WORK, HOME][random.below(3)];
        make(&memory, |s| switch_to(s, in_use, false).map(|_| ()));
        let mut said = vec![in_use.to_string()];
        said.extend((0..7).map(|_| change_something(&memory, &mut random)));
        let id = [WORK, HOME][random.below(2)];
        let between = match seed % 4 {
            0 => Between::Dictated,
            1 => Between::InUse(id),
            2 => Between::Deleted(id),
            _ => Between::DeletedLonger(id),
        };
        some_ways(&memory, between, &said, &mut random, &mut taken);
    }
    assert!(taken.values().sum::<u32>() > 5, "{taken:?}");
}
