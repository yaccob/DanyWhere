//! "Page to Defaults" and "Whole Profile to Defaults" refused: nothing is
//! stored then, in no profile, the value that can't follow the defaults is
//! named, and the window isn't told of a workflow that would go.

use super::*;
use crate::profile_layers::{reset_or_name, reset_profile, ResetRefused};
use crate::settings::AppSettings;
use crate::workflow::planned::{replaced_by, PlannedChange};

const OTHER: &str = "profile_1795300000002";
const OWN_END: &str = "end_1795307930077";

/// The values a person has on the page beside the keys, each its own.
const PLAIN: [(&str, &str); 4] = [
    ("audio_feedback", "true"),
    ("paste_method", "\"none\""),
    ("selected_language", "\"fr\""),
    ("vad_enabled", "false"),
];

/// A reset that is refused: the fields it names (all without them), its
/// reason and the value to blame.
struct Case {
    name: &'static str,
    memory: MemoryFile,
    fields: Option<Vec<&'static str>>,
    reason: String,
    blamed: (&'static str, Option<String>),
}

fn stored(memory: &MemoryFile) -> Value {
    serde_json::to_value(crate::settings::load(memory)).unwrap()
}

fn set(memory: &MemoryFile, scope: &Scope, field: &str, value: Value) {
    crate::settings::update(memory, |settings| {
        crate::profile_layers::set_value(settings, scope, field, value)
    })
    .unwrap_or_else(|refused| panic!("{field}: {refused}"));
}

/// Values of its own in `PROFILE` that nothing refuses, and a second
/// profile with others.
fn with_plain_values(memory: &MemoryFile) {
    crate::settings::update(memory, |settings| {
        let values = settings.default_values.clone().unwrap();
        settings
            .profiles
            .push(crate::profiles::Profile::new(OTHER, "Other", values));
        Ok(())
    })
    .unwrap();
    let other = Scope::Profile {
        id: OTHER.to_string(),
    };
    for (field, value) in PLAIN {
        let value: Value = serde_json::from_str(value).unwrap();
        set(memory, &profile_scope(), field, value.clone());
        set(memory, &other, field, value);
    }
}

/// `memory` with the defaults' lists as an older version left them, which
/// no change here could make; `PROFILE` keeps what it has as its own.
fn with_older_defaults(memory: &MemoryFile, lists: &[(&str, Value)]) -> MemoryFile {
    let settings = crate::settings::load(memory);
    let mut profile = settings.profiles[0].clone();
    assert_eq!(profile.id, PROFILE);
    let mut stored = memory.stored().unwrap();
    let mut defaults = stored["default_values"].clone();
    for (list, value) in lists {
        defaults[*list] = value.clone();
        stored[*list] = value.clone();
        // Told apart from what the defaults have now, entry by entry.
        let then: crate::profiles::ProfileValues =
            serde_json::from_value(defaults.clone()).unwrap();
        crate::profile_layers::own_where_different(&mut profile, &then, list);
    }
    stored["default_values"] = defaults;
    stored["profiles"][0] = serde_json::to_value(&profile).unwrap();
    let older = MemoryFile::holding(stored);
    let _ = crate::settings::load(&older);
    older
}

/// Every field of the page Workflow the cases have values of.
fn page() -> Option<Vec<&'static str>> {
    let lists = ["end_keys", "hold_keys", "instruction_keys", "start_keys"];
    let mut fields: Vec<&str> = PLAIN.iter().map(|(field, _)| *field).collect();
    fields.extend(lists);
    fields.push("workflow");
    Some(fields)
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();

    // Its own end goes, and the defaults' workflow it then follows has an
    // end on its cancel.
    let memory = fresh();
    with_profile(&memory);
    let end = press_end(&page_of(&memory, &Scope::Defaults));
    change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10")).unwrap();
    own_end_in_profile(&memory, "f7");
    let exit_on = |memory: &MemoryFile, scope: &Scope, keys: &str| {
        let mut exits = page_of(memory, scope).exits.into_iter();
        let exit = exits.find(|exit| exit.keys.as_deref() == Some(keys));
        exit.expect(keys).id
    };
    let update = |memory: &MemoryFile, keys: &str| {
        crate::settings::update(memory, |settings| {
            cancel_on(settings, &profile_scope(), keys)
        })
        .unwrap();
    };
    update(&memory, "ctrl+f10");
    with_plain_values(&memory);
    let exit = exit_on(&memory, &Scope::Defaults, "ctrl+f10");
    cases.push(Case {
        name: "an end of the defaults on its cancel",
        memory,
        fields: page(),
        reason: format!("conflict:workflow:{exit}@{PROFILE}"),
        blamed: ("end_keys", Some(OWN_END.to_string())),
    });

    // Its cancel goes back to the defaults' key, which its own workflow has.
    let memory = fresh();
    with_profile(&memory);
    update(&memory, "ctrl+f11");
    let own = press_end(&page_of(&memory, &profile_scope()));
    crate::settings::update(&memory, |settings| {
        cancel_on(settings, &Scope::Defaults, "ctrl+f12")
    })
    .unwrap();
    change(&memory, &profile_scope(), end_on(&own, "ctrl+f12")).unwrap();
    with_plain_values(&memory);
    let exit = exit_on(&memory, &profile_scope(), "ctrl+f12");
    cases.push(Case {
        name: "the defaults' cancel on a key of its workflow",
        memory,
        fields: Some(vec!["paste_method", "bindings"]),
        reason: format!("conflict:workflow:{exit}@{PROFILE}"),
        blamed: ("bindings", Some("cancel".to_string())),
    });

    // Lists of an older version's defaults that couldn't be made here.
    let with_all = || {
        let memory = fresh();
        with_profile(&memory);
        with_plain_values(&memory);
        memory
    };
    let list = |memory: &MemoryFile, name: &str| stored(memory)["default_values"][name].clone();

    for fields in [page(), None] {
        let memory = with_all();
        let first = list(&memory, "end_keys")[0]["id"]
            .as_str()
            .map(String::from);
        cases.push(Case {
            name: "no end in the defaults",
            memory: with_older_defaults(&memory, &[("end_keys", json!([]))]),
            fields: fields.clone(),
            reason: "end-key-last".to_string(),
            blamed: ("end_keys", first),
        });

        let memory = with_all();
        let holds = list(&memory, "hold_keys");
        let ids = holds.as_array().unwrap().iter();
        // Its own entries are kept in the order of their ids.
        let first = ids.filter_map(|hold| hold["id"].as_str()).min();
        let first = first.map(String::from);
        let none = [("start_keys", json!([])), ("hold_keys", json!([]))];
        cases.push(Case {
            name: "nothing to start with in the defaults",
            memory: with_older_defaults(&memory, &none),
            fields: fields.clone(),
            reason: "start-key-last".to_string(),
            blamed: ("hold_keys", first),
        });

        let memory = with_all();
        let mut both = list(&memory, "instruction_keys");
        let end = list(&memory, "end_keys")[0].clone();
        both[0]["shortcut"] = end["shortcut"].clone();
        let id = both[0]["id"].as_str().unwrap().to_string();
        cases.push(Case {
            name: "one key for an end and an instruction in the defaults",
            memory: with_older_defaults(&memory, &[("instruction_keys", both)]),
            fields: fields.clone(),
            reason: format!("conflict:instruction_key:{id}"),
            blamed: ("instruction_keys", Some(id)),
        });

        if platform() == KeyPlatform::Linux {
            let memory = with_all();
            let start = list(&memory, "start_keys")[0].clone();
            let mut ends = list(&memory, "end_keys");
            for (at, end) in ends.as_array_mut().unwrap().iter_mut().enumerate() {
                end["shortcut"] = json!(format!("ctrl+f{}", at + 5));
            }
            let id = start["id"].as_str().unwrap();
            let end = ends[0]["id"].as_str().unwrap().to_string();
            cases.push(Case {
                name: "a start no end of the defaults ends",
                memory: with_older_defaults(&memory, &[("end_keys", ends)]),
                fields,
                reason: format!("start-key-cannot-end:{id}"),
                blamed: ("end_keys", Some(end)),
            });
        }
    }
    cases
}

fn owned(fields: &Option<Vec<&str>>) -> Option<Vec<String>> {
    let fields = fields.as_ref()?;
    Some(fields.iter().map(|field| field.to_string()).collect())
}

/// The reset as its command makes it.
fn reset(memory: &MemoryFile, fields: &Option<Vec<&str>>) -> Result<(), ResetRefused> {
    let mut refused = None;
    let fields = owned(fields);
    let done = crate::settings::update(memory, |settings| {
        reset_or_name(settings, PROFILE, fields.as_deref()).map_err(|refusal| {
            let reason = refusal.reason.clone();
            refused = Some(refusal);
            reason
        })
    });
    done.map(|_| ())
        .map_err(|reason| refused.unwrap_or_else(|| reason.into()))
}

#[test]
fn a_refused_reset_stores_nothing_in_any_profile() {
    for case in cases() {
        let settings = stored(&case.memory);
        let before = (case.memory.stored(), case.memory.kept());
        let (writes, told) = (case.memory.writes(), case.memory.told());
        let refused = reset(&case.memory, &case.fields).expect_err(case.name);
        assert_eq!(refused.reason, case.reason, "{}", case.name);
        let after = (case.memory.stored(), case.memory.kept());
        assert!(after == before, "{}: something is stored", case.name);
        assert_eq!(case.memory.writes(), writes, "{}", case.name);
        assert_eq!(case.memory.told(), told, "{}", case.name);
        assert!(stored(&case.memory) == settings, "{}", case.name);
    }
}

#[test]
fn a_refused_reset_names_the_value_that_cannot_follow() {
    let mut wrong = Vec::new();
    for case in cases() {
        let refused = reset(&case.memory, &case.fields).expect_err(case.name);
        let named = refused.value.map(|value| (value.field, value.entry));
        let (field, entry) = case.blamed;
        let blamed = Some((field.to_string(), entry));
        if named != blamed {
            wrong.push(format!("{}: {named:?} for {blamed:?}", case.name));
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

#[test]
fn a_reset_that_will_be_refused_asks_about_no_workflow() {
    let kept = |memory: &MemoryFile| crate::settings::kept_workflows(memory);
    for case in cases() {
        let id = PROFILE.to_string();
        let planned = match owned(&case.fields) {
            Some(fields) => PlannedChange::ResetValues { id, fields },
            None => PlannedChange::ResetProfile { id },
        };
        let settings = crate::settings::load(&case.memory);
        let asked = replaced_by(
            &settings,
            kept(&case.memory).as_ref(),
            &[planned],
            platform(),
        );
        assert!(asked.is_empty(), "{}: {asked:#?}", case.name);
    }
}

#[test]
fn values_that_only_fit_together_go_back_together() {
    // On the way there one of them alone is refused: its own workflow keeps
    // the defaults' cancel off that key, and goes in the same change.
    let case = cases().remove(1);
    let fields = Some(vec!["paste_method", "bindings", "workflow"]);
    reset(&case.memory, &fields).unwrap();
    let settings = crate::settings::load(&case.memory);
    let profile = &settings.profiles[0];
    assert!(profile.own_entries.is_empty() && !profile.own.contains("workflow"));
    assert!(profile.own.contains("audio_feedback"), "not on that page");
}

#[test]
fn a_profile_that_is_gone_is_refused_without_a_value() {
    let refused = |fields: Option<&[String]>| {
        let mut settings: AppSettings = crate::settings::load(&fresh());
        reset_or_name(&mut settings, "gone", fields).unwrap_err()
    };
    let mut settings = crate::settings::load(&fresh());
    let reason = reset_profile(&mut settings, "gone").unwrap_err();
    assert_eq!(refused(None), ResetRefused::from(reason.clone()));
    let fields = ["paste_method".to_string()];
    assert_eq!(refused(Some(&fields)), ResetRefused::from(reason));
}

/// Another entry of `list` of `PROFILE`'s own, like its first one.
fn one_more(memory: &MemoryFile, list: &str, id: &str, keys: &str) {
    let mut entry = stored(memory)["profiles"][0]["values"][list][0].clone();
    entry["id"] = json!(id);
    entry["shortcut"] = json!(keys);
    crate::settings::update(memory, |settings| {
        crate::profile_layers::set_entry(settings, &profile_scope(), list, id, entry)
    })
    .unwrap();
}

#[test]
fn a_reset_refused_for_two_reasons_names_a_value_of_the_one_it_gives() {
    // Neither an end nor anything to start with in the defaults: no single
    // value could stay to make the rest possible. With several ends no
    // single one of them is refused alone either. Without start and
    // instruction shortcuts the rules are the same on every system.
    let mut wrong = Vec::new();
    for (more_ends, more_holds) in [(false, false), (true, false), (false, true), (true, true)] {
        let memory = fresh();
        for list in ["instruction_keys", "start_keys"] {
            set(&memory, &Scope::Defaults, list, json!([]));
        }
        with_profile(&memory);
        if more_ends {
            one_more(&memory, "end_keys", "end_1795307930078", "f7");
        }
        if more_holds {
            one_more(&memory, "hold_keys", "hold_1795307930079", "f8");
        }
        let none = [("end_keys", json!([])), ("hold_keys", json!([]))];
        let memory = with_older_defaults(&memory, &none);
        for fields in [Some(vec!["end_keys", "hold_keys"]), None] {
            let refused = reset(&memory, &fields).unwrap_err();
            assert_eq!(refused.reason, "end-key-last");
            let named = refused.value.map(|value| value.field);
            if named.as_deref() != Some("end_keys") {
                wrong.push(format!("{more_ends} {more_holds} {fields:?}: {named:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

#[test]
fn a_field_that_is_none_blames_no_value() {
    let memory = fresh();
    with_profile(&memory);
    with_plain_values(&memory);
    let refused = reset(&memory, &Some(vec!["paste_method", "nonsense"])).unwrap_err();
    assert_eq!(refused.value, None, "{}", refused.reason);
}

/// The fields a refusal for `reason` can be about, told from what the reason
/// says and not from the checks.
fn about(reason: &str) -> &'static [&'static str] {
    match reason.split(':').take(2).collect::<Vec<_>>()[..] {
        ["end-key-last"] => &["end_keys"],
        ["start-key-last"] => &["hold_keys", "start_keys"],
        ["start-key-cannot-end", _] => &["end_keys", "start_keys"],
        ["conflict", "instruction_key"] => &["end_keys", "instruction_keys"],
        ["conflict", "workflow"] => &[
            "bindings",
            "end_keys",
            "hold_keys",
            "instruction_keys",
            "start_keys",
            "workflow",
        ],
        _ => panic!("a reason of its own: {reason}"),
    }
}

/// A profile and an older version's defaults by chance.
fn by_chance(next: &mut impl FnMut(usize) -> usize) -> MemoryFile {
    const LISTS: [&str; 4] = ["end_keys", "hold_keys", "instruction_keys", "start_keys"];
    let memory = fresh();
    with_profile(&memory);
    with_plain_values(&memory);
    if next(2) == 0 {
        let end = press_end(&page_of(&memory, &Scope::Defaults));
        let _ = change(&memory, &Scope::Defaults, end_on(&end, "ctrl+f10"));
    }
    for step in 0..next(5) {
        let keys = ["f7", "f8", "ctrl+f10", "ctrl+f11"][next(4)];
        let list = LISTS[next(4)];
        // What is refused here just isn't the profile's.
        let _ = match next(5) {
            0 => crate::settings::update(&memory, |settings| {
                cancel_on(settings, &profile_scope(), keys)
            })
            .map(|_| ()),
            1 => {
                let edit = json!({ "op": "set_hold_ms", "ms": 350 + step });
                change(&memory, &profile_scope(), edit).map(|_| ())
            }
            2 => {
                let entry = stored(&memory)["profiles"][0]["values"][list][0]["id"].clone();
                let entry = entry.as_str().unwrap_or("none").to_string();
                crate::settings::update(&memory, |settings| {
                    let scope = profile_scope();
                    crate::profile_layers::remove_entry(settings, &scope, list, &entry)
                })
                .map(|_| ())
            }
            _ => {
                let mut entry = stored(&memory)["default_values"][list][0].clone();
                let id = format!("own_{step}");
                entry["id"] = json!(id);
                entry["shortcut"] = json!(keys);
                crate::settings::update(&memory, |settings| {
                    let scope = profile_scope();
                    crate::profile_layers::set_entry(settings, &scope, list, &id, entry)
                })
                .map(|_| ())
            }
        };
    }
    let defaults = stored(&memory)["default_values"].clone();
    let mut older = Vec::new();
    for list in LISTS {
        match next(3) {
            0 => older.push((list, json!([]))),
            1 => {
                let mut entries = defaults[list].clone();
                if let Some(first) = entries.get_mut(0) {
                    first["shortcut"] = defaults["end_keys"][0]["shortcut"].clone();
                }
                older.push((list, entries));
            }
            _ => {}
        }
    }
    with_older_defaults(&memory, &older)
}

#[test]
fn any_reset_is_made_as_a_whole_or_names_a_value_of_its_reason() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % below
    };
    let every = [
        "audio_feedback",
        "bindings",
        "end_keys",
        "hold_keys",
        "instruction_keys",
        "paste_method",
        "start_keys",
        "workflow",
    ];
    let (mut made, mut refusals) = (0, 0);
    let mut wrong = Vec::new();
    for round in 0..30 {
        let memory = by_chance(&mut next);
        let fields = match next(4) {
            0 => None,
            1 => Some(every.to_vec()),
            _ => Some(every.into_iter().filter(|_| next(3) > 0).collect()),
        };
        let before = stored(&memory);
        let file = (memory.stored(), memory.kept());
        let within = |field: &str| fields.as_ref().is_none_or(|fields| fields.contains(&field));
        let (own, entries) = ("own", "own_entries");
        match reset(&memory, &fields) {
            Err(refused) => {
                refusals += 1;
                assert!((memory.stored(), memory.kept()) == file, "{round}: stored");
                let held = |value: &crate::profile_layers::ResetValue| match &value.entry {
                    Some(entry) => {
                        let held = &before["profiles"][0][entries][&value.field];
                        let has = |part: &str| {
                            let ids = held[part].as_array();
                            ids.is_some_and(|ids| ids.contains(&json!(entry)))
                        };
                        has("own") || has("off")
                    }
                    None => {
                        let own = before["profiles"][0][own].as_array().unwrap();
                        own.contains(&json!(value.field))
                    }
                };
                let right = refused.value.as_ref().is_some_and(|value| {
                    within(&value.field)
                        && held(value)
                        && about(&refused.reason).contains(&value.field.as_str())
                });
                if !right {
                    wrong.push(format!("{round}: {refused:?} of {fields:?}"));
                }
            }
            Ok(()) => {
                made += 1;
                let after = stored(&memory);
                assert_eq!(after["profiles"][1], before["profiles"][1], "{round}");
                let defaults = &after["default_values"];
                assert_eq!(defaults, &before["default_values"], "{round}");
                let (was, is) = (&before["profiles"][0], &after["profiles"][0]);
                for field in every.iter().filter(|field| **field != "workflow") {
                    if within(field) {
                        assert_eq!(is["values"][field], defaults[field], "{round} {field}");
                    } else {
                        assert_eq!(is["values"][field], was["values"][field], "{round} {field}");
                        assert_eq!(is[entries][field], was[entries][field], "{round} {field}");
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {refusals}: {wrong:#?}",
        wrong.len()
    );
    assert!(made > 3 && refusals > 3, "{made} made, {refusals} refused");
}
