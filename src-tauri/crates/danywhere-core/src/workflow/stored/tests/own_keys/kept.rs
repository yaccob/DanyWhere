//! What a profile holds on keys the defaults' shortcut came onto stays:
//! through a reset and its "Undo", in a file that holds both beside a
//! workflow a person changed, and in a profile that was exported.

use super::*;
use crate::profile_layers::taken_back::{take_back, TakenValues};

/// Every case with the defaults' shortcut on the profile's own keys.
fn covered() -> impl Iterator<Item = (String, Rig, &'static str)> {
    every_case()
        .into_iter()
        .map(|(name, platform, list, theirs, own)| {
            let mut rig = apart(platform, list, theirs, own);
            rig.store(moved_in_the_lists).unwrap();
            (name, rig, list)
        })
}

fn lists_of(rig: &Rig, id: &str) -> Value {
    let values = serde_json::to_value(rig.values(id)).unwrap();
    json!(LISTS.map(|list| values[list].clone()))
}

#[test]
fn an_own_shortcut_reset_to_the_defaults_comes_back_by_undo() {
    type Reset = fn(&mut AppSettings, &str) -> Result<(), String>;
    let ways: [(&str, Reset); 3] = [
        ("one entry", |s, list| {
            crate::profile_layers::reset_entry(s, WORK, list, OWN)
        }),
        ("the page", |s, _| {
            crate::profile_layers::reset_values(s, WORK, &LISTS.map(str::to_string))
        }),
        ("the whole profile", |s, _| {
            crate::profile_layers::reset_profile(s, WORK)
        }),
    ];
    let mut wrong = Vec::new();
    for (name, rig, list) in covered() {
        for (way, reset) in ways {
            let mut rig = Rig {
                settings: rig.settings.clone(),
                kept: rig.kept.clone(),
                platform: rig.platform,
            };
            let (platform, before) = (rig.platform, rig.settings.clone());
            let (lists, does) = (lists_of(&rig, WORK), rig.does_by(WORK, list, KEYS));
            if rig.store(|s| reset(s, list)).is_err() {
                continue;
            }
            let taken = TakenValues::between(&before, &rig.settings, &[], platform);
            if let Err(code) = rig.store(|s| take_back(s, &taken, &[], platform)) {
                wrong.push(format!("{name}, {way}: refused, {code}"));
            } else if rig.does_by(WORK, list, KEYS) != does {
                wrong.push(format!("{name}, {way}: does something else"));
            } else if lists_of(&rig, WORK) != lists {
                wrong.push(format!("{name}, {way}: other lists"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// `rig` as the version before wrote it: the defaults' shortcut came onto
/// [`KEYS`], in front of the profile's own, which stands on `own_keys`.
fn as_before(rig: &Rig, own_keys: &str) -> AppSettings {
    let at = |keys: &str| format!("\"shortcut\":\"{keys}\"");
    let written = serde_json::to_string(&rig.settings).unwrap();
    let written = written.replace(&at(KEYS), &at(own_keys));
    serde_json::from_str(&written.replace(&at(BEFORE), &at(KEYS))).unwrap()
}

/// Keys that overlap in part, as the version before took them: the
/// defaults' keeps the presses only it has.
#[test]
fn a_file_with_keys_that_overlap_in_part_is_read_as_it_was_written() {
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        let mut rig = apart(platform, list, theirs, own);
        rig.settings = as_before(&rig, "ctrl_left+f10");
        let did = rig.does_by(WORK, list, KEYS);
        for time in ["read", "read again"] {
            rig.restart();
            if rig.does_by(WORK, list, KEYS) != did {
                wrong.push(format!("{name}, {time}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// Beside a workflow a person changed the lists stay as they are read: they
/// don't run, and with others the workflow would be made anew from them.
#[test]
fn a_file_that_holds_both_keeps_the_workflow_a_person_changed() {
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        let mut rig = apart(platform, list, theirs, own);
        rig.store(|s| {
            let made = edit_layer(s, WORK, &Edit::SetHoldMs { ms: 640 }, platform);
            made.map(|_| ()).map_err(|refused| refused.code)
        })
        .unwrap();
        let noted = |settings: &AppSettings| {
            Making::of(settings, platform).changed_checksum(&layer(settings, WORK))
        };
        // The version before moved the note along with the lists.
        let (then, both) = (noted(&rig.settings), as_before(&rig, KEYS));
        let written = serde_json::to_string(&both).unwrap();
        assert!(written.contains(&then), "{name}");
        rig.settings = serde_json::from_str(&written.replace(&then, &noted(&both))).unwrap();
        rig.kept = Kept::default();
        let drawn = layer(&rig.settings, WORK).workflow.unwrap();
        for time in ["read", "read again"] {
            rig.restart();
            let now = layer(&rig.settings, WORK).workflow;
            if !now.is_some_and(|now| same_workflow(&now, &drawn)) {
                wrong.push(format!("{name}, {time}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}
