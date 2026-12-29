//! A key renamed in the defaults on the page reaches every profile that
//! holds no shortcut of its own on the new key, whatever another profile
//! has there: also one that set only its post-processing itself, whose
//! workflow is its own. The profile whose shortcuts the new key would meet
//! keeps what it has, until the two no longer meet.
//!
//! Every change here is made as a command of the app makes it: of the
//! settings as they are read from the file.

use super::*;
use crate::profile_layers::taken_back::{take_back, TakenValues};
use crate::prompt_library::PromptOrderEntry;

/// A third profile, for two that hold shortcuts of their own.
const SECOND: &str = "profile_1795300000003";

/// What a profile has set itself: its name here, the field and the value.
type Other = (&'static str, &'static str, Value);

type Entries = Vec<(&'static str, Value)>;

/// The holding of [`holdings`] whose own start and end cover the defaults'.
const COVERS: &str = "start and end";

/// What a profile has of its own that the defaults' start and end on
/// [`BEFORE`] would meet on [`KEYS`], beyond what its lists can settle.
fn holdings() -> Vec<(&'static str, Entries)> {
    let on = |list, id: &str, keys| (list, json!(end(id, keys)));
    let starts = || ("start_keys", json!(start("own_start", KEYS)));
    vec![
        (COVERS, vec![starts(), on("end_keys", OWN, KEYS)]),
        (
            "start and end that post-processes",
            vec![starts(), ("end_keys", posts(OWN, KEYS))],
        ),
        ("end", vec![on("end_keys", OWN, KEYS)]),
        ("hold", vec![on("hold_keys", OWN, KEYS)]),
        (
            "instruction",
            vec![
                on("hold_keys", "own_hold", KEYS),
                on("instruction_keys", OWN, KEYS),
            ],
        ),
        (
            "end on one side",
            vec![on("end_keys", OWN, "ctrl_left+f10")],
        ),
        // An end too, so that its workflow is its own: beside one that is the
        // defaults' the page refuses the new key, and names the profile.
        ("cancel", vec![on("end_keys", OWN, "ctrl+f9")]),
    ]
}

/// What the defaults' keys coming onto [`KEYS`] changed for the profile with
/// `holding`, which ran `was` before. It keeps all it had, but where its own
/// start and end have the new keys just as the defaults' do: there its own
/// two take the place of theirs, and nothing is left on their old keys.
fn changed_for_the_own(holding: &str, rig: &Rig, was: &Made) -> bool {
    let now = rig.runs(WORK);
    if holding != COVERS {
        return !same_shape(&now.workflow, &was.workflow);
    }
    !rig.does(WORK, BEFORE).is_empty()
        || rig.on_keys(WORK, "start_keys", KEYS) != ["own_start"]
        || rig.on_keys(WORK, "end_keys", KEYS) != [OWN]
        || LISTS
            .iter()
            .any(|list| !rig.on_keys(WORK, list, BEFORE).is_empty())
}

/// What a profile without shortcuts of its own may have set itself.
fn others() -> Vec<Other> {
    vec![
        ("nothing", "", Value::Null),
        (
            "always post-processes",
            "post_process_mode",
            json!(PostProcessMode::Always),
        ),
        (
            "never post-processes",
            "post_process_mode",
            json!(PostProcessMode::Never),
        ),
        (
            "a prompt",
            "post_process_prompt_order",
            json!([PromptOrderEntry::new("own_prompt", true)]),
        ),
        ("a model", "post_process_models", json!({"openai": "own"})),
        ("the names' check", "word_list_llm_check", json!(true)),
    ]
}

fn scope(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

/// Gives profile `id` the shortcuts of `holding`, and for "cancel" that one.
fn give(rig: &mut Rig, id: &str, holding: &str, entries: &Entries) {
    let mut changes: BTreeMap<&'static str, Value> = BTreeMap::new();
    for (list, entry) in entries {
        let now = changes.remove(list);
        let mut now =
            now.unwrap_or_else(|| serde_json::to_value(rig.values(id)).unwrap()[*list].clone());
        now.as_array_mut().unwrap().push(entry.clone());
        changes.insert(*list, now);
    }
    let changes: Vec<_> = changes.into_iter().collect();
    rig.store(|s| set_profile_values(s, id, &changes)).unwrap();
    if holding == "cancel" {
        let mut cancel = rig.values(id).bindings["cancel"].clone();
        cancel.current_binding = KEYS.to_string();
        rig.store(|s| {
            crate::profile_layers::set_entry(s, &scope(id), "bindings", "cancel", json!(cancel))
        })
        .unwrap();
    }
}

/// Defaults that start and end on [`BEFORE`] too, `WORK` with `holding`,
/// [`FOLLOWS`] with `other` as its own, [`SECOND`] with nothing.
fn beside(platform: KeyPlatform, holding: Option<&(&'static str, Entries)>, other: &Other) -> Rig {
    let mut rig = Rig::on(platform);
    rig.settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let values = rig.values(DEFAULT_PROFILE_ID);
    let second = crate::profiles::Profile::new(SECOND, SECOND, values);
    rig.settings.profiles.push(second);
    rig.restart();
    let theirs = [
        ("start_keys", json!(start(THEIRS, BEFORE))),
        ("end_keys", json!(end("te", BEFORE))),
    ];
    let mut rig = onto(rig, &theirs, &[]);
    if let Some((name, entries)) = holding {
        give(&mut rig, WORK, name, entries);
    }
    let (_, field, value) = other;
    if !field.is_empty() {
        rig.store(|s| crate::profile_layers::set_value(s, &scope(FOLLOWS), field, value.clone()))
            .unwrap();
    }
    rig.restart();
    rig
}

/// What a profile's lists and own entries are, its bindings aside.
fn state(rig: &Rig, id: &str) -> Value {
    let profile = rig.settings.profiles.iter().find(|p| p.id == id).unwrap();
    let values = serde_json::to_value(&profile.values).unwrap();
    json!([
        LISTS.map(|list| values[list].clone()),
        profile.own,
        profile.own_entries,
    ])
}

fn states(rig: &Rig) -> Vec<Value> {
    [WORK, FOLLOWS, SECOND].map(|id| state(rig, id)).to_vec()
}

fn copy(rig: &Rig) -> Rig {
    Rig {
        settings: rig.settings.clone(),
        kept: rig.kept.clone(),
        platform: rig.platform,
    }
}

/// Runs `check` as on each system, whichever one the test runs on.
fn on_each_system(mut check: impl FnMut(KeyPlatform)) {
    for platform in SYSTEMS {
        crate::settings::on_system(platform, || check(platform));
    }
}

/// Every system and holding beside each of `others`, with a name.
fn cases(others: &[Other], mut check: impl FnMut(&str, &str, Rig, Rig) -> Vec<String>) {
    let (mut wrong, mut cases) = (Vec::new(), 0);
    on_each_system(|platform| {
        for holding in &holdings() {
            for other in others {
                let name = format!("{platform:?}, {} beside {}", holding.0, other.0);
                let rig = beside(platform, Some(holding), other);
                let alone = beside(platform, None, other);
                wrong.extend(check(&name, holding.0, rig, alone));
                cases += 1;
            }
        }
    });
    assert!(
        wrong.is_empty(),
        "{} in {cases} cases: {wrong:#?}",
        wrong.len()
    );
}

/// Where the profile runs in `rig` what it runs in `alone`, where no
/// profile holds a shortcut of its own.
fn differs(name: &str, rig: &Rig, alone: &Rig, ids: &[&str]) -> Vec<String> {
    let differ = ids.iter().filter(|id| {
        let (here, there) = (rig.runs(id), alone.runs(id));
        !same_shape(&here.workflow, &there.workflow)
    });
    differ
        .map(|id| format!("{name}: {id} runs something else"))
        .collect()
}

const NONE_OWN: [&str; 3] = [DEFAULT_PROFILE_ID, FOLLOWS, SECOND];

#[test]
fn a_renamed_key_reaches_a_profile_without_own_shortcuts_whatever_another_holds() {
    cases(&others(), |name, holding, mut rig, mut alone| {
        let own = rig.runs(WORK);
        for rig in [&mut rig, &mut alone] {
            rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
        }
        let mut wrong = Vec::new();
        for time in ["changed", "read", "read again"] {
            let name = format!("{name}, {time}");
            wrong.extend(differs(&name, &rig, &alone, &NONE_OWN));
            if rig.does(FOLLOWS, KEYS).is_empty() || !rig.does(FOLLOWS, BEFORE).is_empty() {
                wrong.push(format!("{name}: the old key"));
            }
            if changed_for_the_own(holding, &rig, &own) {
                wrong.push(format!(
                    "{name}: the profile with its own runs something else"
                ));
            }
            rig.restart();
            alone.restart();
        }
        wrong
    });
}

/// By the undo, and by renaming it back.
#[test]
fn a_renamed_key_taken_back_leaves_every_profile_as_it_was() {
    cases(&others()[..2], |name, _, rig, _| {
        let was = states(&rig);
        let mut wrong = Vec::new();
        for way in ["undo", "renamed back"] {
            let mut rig = copy(&rig);
            let undo = rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
            rig.restart();
            if way == "undo" {
                rig.edit(DEFAULT_PROFILE_ID, &undo.unwrap()).unwrap();
            } else {
                rig.rename(DEFAULT_PROFILE_ID, KEYS, BEFORE).unwrap();
            }
            for time in ["changed", "read"] {
                if states(&rig) != was {
                    wrong.push(format!("{name}, {way}, {time}: another state"));
                }
                rig.restart();
            }
        }
        wrong
    });
}

/// One renaming that met a profile's own shortcut stops none after it.
#[test]
fn the_next_renaming_reaches_every_profile() {
    cases(&others()[..2], |name, _, mut rig, mut alone| {
        for rig in [&mut rig, &mut alone] {
            rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
            rig.restart();
            rig.rename(DEFAULT_PROFILE_ID, "ctrl+f1", "ctrl+f2")
                .unwrap();
            rig.restart();
        }
        let mut wrong = differs(name, &rig, &alone, &NONE_OWN);
        if rig.does(WORK, "ctrl+f2").is_empty() || !rig.does(WORK, "ctrl+f1").is_empty() {
            wrong.push(format!("{name}: not in the profile with its own"));
        }
        for rig in [&mut rig, &mut alone] {
            rig.rename(DEFAULT_PROFILE_ID, KEYS, "ctrl+f4").unwrap();
            rig.restart();
        }
        wrong.extend(differs(name, &rig, &alone, &NONE_OWN));
        if rig.does(WORK, "ctrl+f4").is_empty() || !rig.does(WORK, BEFORE).is_empty() {
            wrong.push(format!("{name}: still on its old key once nothing is met"));
        }
        wrong
    });
}

/// Of three profiles two hold shortcuts of their own, one of them where the
/// new key is: the other one follows as well.
#[test]
fn of_two_profiles_with_own_shortcuts_only_the_one_that_is_met_stays() {
    let mut wrong = Vec::new();
    on_each_system(|platform| {
        for holding in &holdings() {
            for other in &others()[..2] {
                let name = format!("{platform:?}, {} beside {}", holding.0, other.0);
                let mut rig = beside(platform, Some(holding), other);
                let mut alone = beside(platform, None, other);
                for rig in [&mut rig, &mut alone] {
                    let own = vec![("end_keys", json!(end("o2", "ctrl+f8")))];
                    give(rig, SECOND, "", &own);
                    rig.restart();
                }
                let own = rig.runs(WORK);
                for rig in [&mut rig, &mut alone] {
                    rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
                    rig.restart();
                }
                wrong.extend(differs(&name, &rig, &alone, &NONE_OWN));
                if changed_for_the_own(holding.0, &rig, &own) {
                    wrong.push(format!("{name}: the profile with its own"));
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// Set in the lists, a key goes the way it goes on the page.
#[test]
fn a_key_moved_in_the_lists_goes_as_far_as_one_renamed_on_the_page() {
    cases(&others()[..2], |name, holding, rig, mut alone| {
        let own = rig.runs(WORK);
        let mut lists = copy(&rig);
        lists.store(moved_in_the_lists).unwrap();
        alone.store(moved_in_the_lists).unwrap();
        let mut page = rig;
        page.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
        let mut wrong = Vec::new();
        for time in ["changed", "read"] {
            let name = format!("{name}, {time}");
            wrong.extend(differs(&name, &lists, &alone, &NONE_OWN));
            if changed_for_the_own(holding, &lists, &own) {
                wrong.push(format!(
                    "{name}: the profile with its own runs something else"
                ));
            }
            if states(&lists) != states(&page) {
                wrong.push(format!("{name}: other lists than by the page"));
            }
            for rig in [&mut lists, &mut alone, &mut page] {
                rig.restart();
            }
        }
        wrong
    });
}

/// One of the defaults' the profile's own had covered goes on to a key the
/// profile holds in another list.
#[test]
fn a_covered_key_that_moves_on_never_comes_onto_another_own_one() {
    on_each_system(|platform| {
        let mut rig = with_entries(
            platform,
            &[("end_keys", posts(THEIRS, BEFORE))],
            &[
                ("end_keys", json!(end(OWN, KEYS))),
                ("hold_keys", json!(end("own_hold", "ctrl+f4"))),
            ],
        );
        rig.store(|s| {
            let never = json!(PostProcessMode::Never);
            crate::profile_layers::set_value(s, &scope(FOLLOWS), "post_process_mode", never)
        })
        .unwrap();
        rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
        rig.restart();
        let own = rig.runs(WORK);
        let undo = rig.rename(DEFAULT_PROFILE_ID, KEYS, "ctrl+f4").unwrap();
        for time in ["changed", "read", "read again"] {
            let now = rig.runs(WORK).workflow;
            assert!(same_shape(&now, &own.workflow), "{platform:?}, {time}");
            assert!(
                !rig.does(FOLLOWS, "ctrl+f4").is_empty(),
                "{platform:?}, {time}"
            );
            rig.restart();
        }
        let mut undone = copy(&rig);
        undone.edit(DEFAULT_PROFILE_ID, &undo.unwrap()).unwrap();
        assert!(
            same_shape(&undone.runs(WORK).workflow, &own.workflow),
            "{platform:?}"
        );
        rig.rename(DEFAULT_PROFILE_ID, "ctrl+f4", "ctrl+f9")
            .unwrap();
        for id in [WORK, FOLLOWS] {
            assert!(!rig.does(id, "ctrl+f9").is_empty(), "{platform:?}, {id}");
        }
    });
}

/// The own shortcuts reset let the new key in; their "Undo" brings back all
/// the profile had, the old key too.
#[test]
fn own_shortcuts_reset_and_brought_back_find_the_old_key_again() {
    type Reset = fn(&mut AppSettings) -> Result<(), String>;
    let ways: [(&str, Reset); 2] = [
        ("the page", |s| {
            let mut fields = LISTS.map(str::to_string).to_vec();
            fields.push("bindings".to_string());
            crate::profile_layers::reset_values(s, WORK, &fields)
        }),
        ("the whole profile", |s| {
            crate::profile_layers::reset_profile(s, WORK)
        }),
    ];
    let nothing = &others()[0];
    let mut wrong = Vec::new();
    on_each_system(|platform| {
        for holding in &holdings() {
            for (way, reset) in ways {
                let name = format!("{platform:?}, {}, {way}", holding.0);
                let mut rig = beside(platform, Some(holding), nothing);
                rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
                rig.restart();
                let (before, was) = (rig.settings.clone(), states(&rig));
                rig.store(reset).unwrap();
                if rig.does(WORK, KEYS) != rig.does(DEFAULT_PROFILE_ID, KEYS) {
                    wrong.push(format!("{name}: the reset leaves it behind"));
                }
                let taken = TakenValues::between(&before, &rig.settings, &[], platform);
                rig.store(|s| take_back(s, &taken, &[], platform)).unwrap();
                for time in ["taken back", "read"] {
                    if states(&rig) != was {
                        wrong.push(format!("{name}, {time}: another state"));
                    }
                    rig.restart();
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// While the profile stays on the old key, the defaults may give that one to
/// another shortcut: the profile keeps what the key does there.
#[test]
fn what_the_defaults_put_on_the_old_key_leaves_a_profile_that_kept_it_alone() {
    let mut wrong = Vec::new();
    on_each_system(|platform| {
        for holding in holdings().iter().filter(|holding| holding.0 != COVERS) {
            for renamed in [true, false] {
                let name = format!("{platform:?}, {}, renamed: {renamed}", holding.0);
                let mut rig = beside(platform, Some(holding), &others()[1]);
                let own = rig.runs(WORK);
                rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
                rig.restart();
                let without_f1 = rig.does(WORK, BEFORE);
                if renamed {
                    rig.rename(DEFAULT_PROFILE_ID, "ctrl+f1", BEFORE).unwrap();
                } else {
                    let ends = with(
                        &rig.values(DEFAULT_PROFILE_ID),
                        "end_keys",
                        posts("new", BEFORE),
                    );
                    rig.store(|s| set_default_values(s, &[("end_keys", ends)]))
                        .unwrap();
                }
                for time in ["changed", "read"] {
                    if !same_shape(&rig.runs(WORK).workflow, &own.workflow)
                        || rig.does(WORK, BEFORE) != without_f1
                    {
                        wrong.push(format!("{name}, {time}: the profile runs something else"));
                    }
                    if rig.does(FOLLOWS, BEFORE).is_empty() {
                        wrong.push(format!("{name}, {time}: not in the one that follows"));
                    }
                    rig.restart();
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// While the profile stays on the old key, the defaults may give that one to
/// cancel, which the profile follows too: refused, or kept out of it, but
/// never on one key with a shortcut the profile kept there.
#[test]
fn the_defaults_cancel_on_the_old_key_never_meets_what_a_profile_kept_there() {
    let mut wrong = Vec::new();
    on_each_system(|platform| {
        let kept = |holding: &&(&str, Entries)| ![COVERS, "cancel"].contains(&holding.0);
        for holding in holdings().iter().filter(kept) {
            let mut rig = beside(platform, Some(holding), &others()[1]);
            rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
            rig.restart();
            let mut cancel = rig.values(DEFAULT_PROFILE_ID).bindings["cancel"].clone();
            cancel.current_binding = BEFORE.to_string();
            let put = rig.store(|s| {
                let cancel = json!(cancel);
                crate::profile_layers::set_entry(s, &Scope::Defaults, "bindings", "cancel", cancel)
            });
            for time in ["changed", "read"] {
                let cancels = rig.values(WORK).bindings["cancel"].current_binding == BEFORE;
                let on_it = |list: &&str| !rig.on_keys(WORK, list, BEFORE).is_empty();
                if cancels && LISTS.iter().any(on_it) {
                    let name = format!("{platform:?}, {}, {time}, {put:?}", holding.0);
                    wrong.push(format!("{name}: cancel and a shortcut on one key"));
                }
                rig.restart();
            }
        }
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// An end of the defaults switched off in a profile whose own start is on
/// its key comes back there when it is reset: the two belong together.
#[test]
fn an_entry_switched_on_again_comes_onto_the_keys_of_an_own_one() {
    on_each_system(|platform| {
        let mut rig = Rig::on(platform);
        rig.store(|s| {
            let ends = json!([end("e1", "ctrl+f1"), end("e2", "ctrl+f2")]);
            set_default_values(
                s,
                &[
                    ("end_keys", ends),
                    ("start_keys", json!([start("s", "ctrl+f1")])),
                ],
            )
        })
        .unwrap();
        rig.store(|s| {
            crate::profile_layers::remove_entry(s, &scope(WORK), "end_keys", "e2")?;
            let starts = json!([start("s", "ctrl+f1"), start(OWN, "ctrl+f2")]);
            let ends = json!([end("e1", "ctrl+f1"), end("own_end", "ctrl+f3")]);
            // Linux wants an end on each start's keys.
            if crate::settings::system_platform() == KeyPlatform::Linux {
                return Ok(());
            }
            set_profile_values(s, WORK, &[("start_keys", starts), ("end_keys", ends)])
        })
        .unwrap();
        rig.restart();
        rig.store(|s| crate::profile_layers::reset_entry(s, WORK, "end_keys", "e2"))
            .unwrap();
        for time in ["reset", "read"] {
            assert_eq!(
                rig.on_keys(WORK, "end_keys", "ctrl+f2"),
                ["e2"],
                "{platform:?}, {time}"
            );
            rig.restart();
        }
    });
}

/// The defaults' start, hold and end renamed off a key and back onto it, beside a
/// profile that has the end as its own there: on the page, by its undo and
/// in the lists. Its end stays where it is all the time, and the others
/// are back on it, as the defaults have all three there again.
#[test]
fn a_key_renamed_back_finds_a_profile_s_own_version_of_its_end_again() {
    let mut wrong = Vec::new();
    on_each_system(|platform| {
        for treatment in [
            (|end| end.append_text = "{Enter}".to_string()) as Treatment,
            |end| end.append_text = "own".to_string(),
        ] {
            let hold = [("hold_keys", json!(end("th", BEFORE)))];
            let mut rig = onto(beside(platform, None, &others()[1]), &hold, &[]);
            let mut ends = rig.values(WORK).end_keys;
            treatment(ends.iter_mut().find(|end| end.id == "te").unwrap());
            rig.store(|s| set_profile_values(s, WORK, &[("end_keys", json!(ends))]))
                .unwrap();
            rig.restart();
            let (was, runs) = (states(&rig), rig.runs(WORK));
            for way in ["renamed back", "undo", "lists"] {
                let mut rig = copy(&rig);
                let undo = rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
                rig.restart();
                let name = format!("{platform:?}, {way}, {:?}", ends.last().unwrap());
                // On Linux a recording started so could never end.
                let follows = platform != KeyPlatform::Linux;
                if rig.on_keys(WORK, "start_keys", KEYS).is_empty() == follows {
                    wrong.push(format!("{name}: its start follows: {}", !follows));
                }
                if rig.on_keys(WORK, "end_keys", BEFORE) != ["te"] {
                    wrong.push(format!("{name}: its own end has moved"));
                }
                match way {
                    "undo" => rig.edit(DEFAULT_PROFILE_ID, &undo.unwrap()).map(|_| ()),
                    "lists" => rig.store(|s| {
                        let values = s.default_values.clone().unwrap();
                        let mut starts = values.start_keys;
                        for key in starts.iter_mut().filter(|key| key.id == THEIRS) {
                            key.shortcut = BEFORE.to_string();
                        }
                        let mut lists = [values.hold_keys, values.end_keys];
                        let keys = lists.iter_mut().flatten();
                        for key in keys.filter(|key| ["th", "te"].contains(&key.id.as_str())) {
                            key.shortcut = BEFORE.to_string();
                        }
                        let [holds, ends] = lists;
                        let changes = [
                            ("start_keys", json!(starts)),
                            ("hold_keys", json!(holds)),
                            ("end_keys", json!(ends)),
                        ];
                        set_default_values(s, &changes)
                    }),
                    _ => rig.rename(DEFAULT_PROFILE_ID, KEYS, BEFORE).map(|_| ()),
                }
                .unwrap();
                for time in ["changed", "read"] {
                    if states(&rig) != was || !same_shape(&rig.runs(WORK).workflow, &runs.workflow)
                    {
                        wrong.push(format!("{name}, {time}: not as it was"));
                    }
                    rig.restart();
                }
            }
        }
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// The profile's own version of the end sends to a language model and the
/// defaults' doesn't, or their hold shortcut does and the own end doesn't:
/// renamed onto that end's keys, nothing of the defaults comes there, or the
/// plain command from outside, or the own keys, would begin to send.
#[test]
fn a_key_renamed_onto_a_profile_s_own_version_of_its_end_never_begins_to_send() {
    let mut wrong = Vec::new();
    on_each_system(|platform| {
        for own_sends in [true, false] {
            let name = format!("{platform:?}, own sends: {own_sends}");
            let hold = entry("hold_keys", "th", BEFORE, &|key| {
                key.post_processes = !own_sends
            });
            let rig = beside(platform, None, &others()[0]);
            let mut rig = onto(rig, &[("hold_keys", hold)], &[]);
            let mut ends = rig.values(WORK).end_keys;
            let own = ends.iter_mut().find(|end| end.id == "te").unwrap();
            own.shortcut = KEYS.to_string();
            own.post_processes = own_sends;
            // Linux wants an end on each start's keys.
            ends.push(end("beside", BEFORE));
            let changes = [("end_keys", json!(ends))];
            rig.store(|s| set_profile_values(s, WORK, &changes))
                .unwrap();
            rig.restart();
            let own = rig.runs(WORK);
            rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
            for time in ["changed", "read"] {
                if !same_shape(&rig.runs(WORK).workflow, &own.workflow) {
                    wrong.push(format!("{name}, {time}: runs something else"));
                }
                if rig.does(DEFAULT_PROFILE_ID, KEYS).is_empty() {
                    wrong.push(format!("{name}, {time}: not in the defaults"));
                }
                rig.restart();
            }
        }
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}
