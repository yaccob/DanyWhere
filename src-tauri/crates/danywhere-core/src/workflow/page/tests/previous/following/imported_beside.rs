//! Imports of a profile beside the profile itself: what is changed and undone
//! in the one ends as the same in the other.

use super::imported_between::{does_otherwise, imported};
use super::undone_in_defaults::{
    held, made, one_end_unchecked, scope_of, three_profiles, three_profiles_by_the_lists, undone,
    OTHER,
};
use super::*;
use crate::workflow::templates::Template;

const BASE: i64 = 1_795_400_000_000;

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

/// The same change made in a profile and in its import, the defaults changed
/// since, and both undone: both undos go through or both are turned down, and
/// both profiles do the same afterwards.
#[test]
fn an_undo_in_an_import_ends_as_the_same_one_in_the_profile() {
    let start = three_profiles();
    let steps_of = |memory: &MemoryFile, scope: &Scope, typed: bool| {
        let end = end_in(memory, scope);
        let steps = steps_with_key(&end.steps, typed);
        json!({ "op": "set_steps_of_end", "exit": end.id, "steps": steps })
    };
    let a_box = |memory: &MemoryFile, scope: Scope| PlannedChange::EditWorkflow {
        edit: steps_of(memory, &scope, true),
        scope,
    };
    let a_template = |_: &MemoryFile, scope: Scope| PlannedChange::ApplyTemplate {
        scope,
        template: Template::SeparateKeys,
    };
    let an_end = |_: &MemoryFile, scope: Scope| {
        let end = crate::end_keys::EndKey {
            id: "end_1800000000007".to_string(),
            shortcut: "f9".to_string(),
            ..Default::default()
        };
        PlannedChange::SetEntry {
            scope,
            field: "end_keys".to_string(),
            entry_id: end.id.clone(),
            entry: json!(end),
        }
    };
    type Made<'a> = &'a dyn Fn(&MemoryFile, Scope) -> PlannedChange;
    // Whether the undo goes through: a new end of the defaults comes into
    // both, so what either undo writes over is another by then.
    let cases: [(&str, &str, Made, bool, bool); 5] = [
        ("a box", PROFILE, &a_box, false, true),
        ("a box", PROFILE, &a_box, true, false),
        ("a box beside an end of its own", OTHER, &a_box, false, true),
        ("a template", OTHER, &a_template, true, false),
        ("a new end", PROFILE, &an_end, false, true),
    ];
    for (what, from, change, end_since, goes) in cases {
        let case = format!("{what} in {from}, a new end since: {end_since}");
        let memory = copy_of(&start);
        let twin = imported(&memory, from, BASE, what);
        let undos = [from, twin.as_str()].map(|id| {
            let change = change(&memory, scope_of(id));
            let undo = made(&memory, change).unwrap_or_else(|code| panic!("{case}: {code}"));
            undo.expect("an undo")
        });
        if end_since {
            end_in_the_list(&memory, &Scope::Defaults, "end_1800000000006", "f11");
        }
        let one = undone(&memory, &scope_of(from), &undos[0]);
        let other = undone(&memory, &scope_of(&twin), &undos[1]);
        assert_eq!(one, other, "{case}");
        assert_eq!(one.is_ok(), goes, "{case}: {one:?}");
        let apart = does_otherwise(&held(&memory), from, &twin);
        assert_eq!(apart, Vec::<String>::new(), "{case}");
    }
}
