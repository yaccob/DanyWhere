//! What a profile holds on keys the defaults' shortcut came onto stays:
//! through a reset and its "Undo", in a file that holds both beside a
//! workflow a person changed, and in a profile that was exported.

use super::*;
use crate::profile_layers::taken_back::{take_back, TakenValues};
use crate::settings::KeyboardImplementation;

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

/// `rig` with a workflow a person changed in the profile, as the version
/// before wrote it: its lists hold both on [`KEYS`].
fn both_beside_a_changed_workflow(mut rig: Rig) -> Rig {
    let platform = rig.platform;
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
    assert!(written.contains(&then));
    rig.settings = serde_json::from_str(&written.replace(&then, &noted(&both))).unwrap();
    rig.kept = Kept::default();
    rig
}

/// Every layer of `settings` whose workflow isn't one: what stood in its
/// place while the settings were completed.
fn left_behind(settings: &AppSettings) -> Vec<String> {
    let profiles = settings.profiles.iter().map(|p| (p.id.as_str(), &p.values));
    let defaults = settings.default_values.iter().map(|v| ("default", v));
    let layers = profiles.chain(defaults).map(|(id, v)| (id, &v.workflow));
    let layers = layers.chain([("in use", &settings.workflow)]);
    let left = layers.filter(|(_, w)| w.as_ref().is_some_and(|w| w.get("exits").is_none()));
    left.map(|(id, _)| id.to_string()).collect()
}

/// Beside a workflow a person changed the lists stay as they are read: they
/// don't run, and with others the workflow would be made anew from them.
/// So too in a file with a value that doesn't read, where the profile is the
/// one in use, and beside defaults with a changed workflow of their own.
#[test]
fn a_file_that_holds_both_keeps_the_workflow_a_person_changed() {
    type Written = fn(&mut Rig, &mut Value);
    let files: [(&str, Written); 4] = [
        ("as it is", |_, _| ()),
        ("a value that doesn't read", |_, stored| {
            stored["hold_threshold_ms"] = json!("not a number");
        }),
        ("a value of the profile that doesn't read", |_, stored| {
            let profiles = stored["profiles"].as_array_mut().unwrap();
            let work = profiles.iter_mut().find(|p| p["id"] == WORK).unwrap();
            work["values"]["word_lists"] = json!("not a list");
        }),
        ("the profile in use", |rig, stored| {
            crate::profiles::switch_to(&mut rig.settings, WORK, false).unwrap();
            *stored = serde_json::to_value(&rig.settings).unwrap();
        }),
    ];
    let mut wrong = Vec::new();
    // What the two shortcuts do with the text says nothing of a workflow that
    // stays as it is drawn: one way they differ is enough.
    let cases = every_case().into_iter();
    for (name, platform, list, theirs, own) in cases.filter(|case| case.0.ends_with(WAYS[0].0)) {
        for (file, write) in files {
            let mut rig = both_beside_a_changed_workflow(apart(platform, list, theirs, own));
            let drawn = layer(&rig.settings, WORK).workflow.unwrap();
            let lists = lists_of(&rig, WORK);
            let mut stored = serde_json::to_value(&rig.settings).unwrap();
            write(&mut rig, &mut stored);
            rig.settings = crate::settings::loaded_for(&facts(platform), stored);
            for time in ["read", "read again"] {
                rig.restart();
                let now = layer(&rig.settings, WORK).workflow;
                if !now.is_some_and(|now| same_workflow(&now, &drawn)) {
                    wrong.push(format!("{name}, {file}, {time}: another workflow"));
                }
                if lists_of(&rig, WORK) != lists {
                    wrong.push(format!("{name}, {file}, {time}: other lists"));
                }
                let left = left_behind(&rig.settings);
                if !left.is_empty() {
                    wrong.push(format!("{name}, {file}, {time}: left in {left:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// What stands in the place of a changed workflow while the settings are
/// completed goes again in every layer, also where nothing comes back: a
/// profile without an id, and two of one id.
#[test]
fn nothing_of_what_stood_in_for_a_workflow_stays() {
    let mut rig = Rig::on(KeyPlatform::Macos);
    let changed = |s: &mut AppSettings, id: &str| {
        let made = edit_layer(s, id, &Edit::SetHoldMs { ms: 640 }, KeyPlatform::Macos);
        made.map(|_| ()).map_err(|refused| refused.code)
    };
    for id in [WORK, FOLLOWS, DEFAULT_PROFILE_ID] {
        rig.store(|s| changed(s, id)).unwrap();
    }
    let mut stored = serde_json::to_value(&rig.settings).unwrap();
    let whole = stored.clone();
    let aside = Aside::take(&mut stored);
    let mut without: AppSettings = serde_json::from_value(stored).unwrap();
    assert_eq!(left_behind(&without).len(), 4, "a note in each layer");
    let twin = without.profiles[0].clone();
    without.profiles.push(twin);
    without.profiles[1].id = "renamed_meanwhile".into();
    aside.put_back(&mut without);
    assert_eq!(left_behind(&without), Vec::<String>::new());
    let back = |settings: &AppSettings, at: usize| settings.profiles[at].values.workflow.clone();
    let whole: AppSettings = serde_json::from_value(whole).unwrap();
    assert_eq!(back(&without, 0), back(&whole, 0));
    assert_eq!((back(&without, 1), back(&without, 2)), (None, None));
    assert_eq!(without.workflow, whole.workflow);
}

/// `rig` as a file that has the defaults' shortcuts on `theirs` and the
/// profile's own on `own`, read by nobody yet.
fn written_on(rig: &Rig, theirs: &[&str], own: &str) -> Rig {
    let at = |keys: &str| format!("\"shortcut\":\"{keys}\"");
    let written = without_workflows(serde_json::to_value(&rig.settings).unwrap());
    let mut written = written.to_string().replace(&at(KEYS), &at(own));
    for (before, keys) in [BEFORE, BEFORE_TOO].into_iter().zip(theirs) {
        written = written.replace(&at(before), &at(keys));
    }
    Rig {
        settings: serde_json::from_str(&written).unwrap(),
        kept: Kept::default(),
        platform: rig.platform,
    }
}

/// A file that tells the defaults' shortcut and the profile's own apart by a
/// side: each press goes on doing what it did, and none sends anew. On the
/// very same keys the own one wins, unless it would send or press more; of
/// two start shortcuts it always does, and the press stays the same, since a
/// start shortcut says nothing of the text. An instruction shortcut has a
/// side in no file (the recorder took none any more when their list came),
/// and `key_sides` doesn't know them: they are only held to the sending.
/// The versions before leave a file as it is where the defaults have one
/// shortcut for each side and the profile a third for either.
#[test]
fn a_file_with_a_side_on_either_shortcut_goes_on_by_each_press() {
    let mut wrong = Vec::new();
    // Every way the two can differ where they say what happens to the text, on
    // one system; else one that sends more by the defaults' and one that does
    // by the own one, on the others for a start and an end.
    let cases = every_case()
        .into_iter()
        .filter(|(name, platform, list, ..)| {
            let sends = WAYS[..2].iter().any(|(way, ..)| name.ends_with(way));
            match (platform, *list) {
                (KeyPlatform::Macos, "end_keys" | "hold_keys") => true,
                (KeyPlatform::Macos, _) | (_, "start_keys" | "end_keys") => sends,
                _ => false,
            }
        });
    for (name, platform, list, theirs, own) in cases {
        let one = apart(platform, list, theirs, own);
        let two = apart_in(platform, [list, list], &[BEFORE, BEFORE_TOO], theirs, own);
        // Which key has the side, and whether another beside it has one, says
        // nothing of the text: once is enough.
        let once = platform == KeyPlatform::Macos && list == "end_keys";
        let others = once && name.ends_with(WAYS[0].0);
        let held = ["ctrl", "shift", "alt", "ctrl_left+alt"];
        for held in &held[..if others { 4 } else { 1 }] {
            let keys = |side: &str| format!("{held}{side}+f10");
            let (either, left, right) = (keys(""), keys("_left"), keys("_right"));
            for (their_keys, own_keys) in [
                (vec![left.as_str()], &either),
                (vec![&right], &either),
                (vec![&either], &left),
                (vec![&left], &right),
                (vec![&left], &left),
                (vec![&left, &right], &either),
            ] {
                let made = if their_keys.len() == 1 { &one } else { &two };
                let mut rig = written_on(made, &their_keys, own_keys);
                let presses = [left.as_str(), right.as_str(), "ctrl+f12"];
                let [was_left, was_right, nothing] = rig.plays(WORK, presses);
                let own_wins = their_keys == [own_keys] && !name.contains(MORE);
                for time in ["read", "read again"] {
                    rig.restart();
                    let [now_left, now_right, _] = rig.plays(WORK, presses);
                    for (side, was, now) in [
                        ("left", &was_left, now_left),
                        ("right", &was_right, now_right),
                    ] {
                        // A side goes where nothing else is on the keys: the
                        // other one, which did nothing, does the same then.
                        if *was == nothing {
                            continue;
                        }
                        let case = format!("{name}, {their_keys:?} / {own_keys}, {side}, {time}");
                        if now != *was && !own_wins && list != "instruction_keys" {
                            wrong.push(format!("{case}: does something else"));
                        }
                        if sends_newly(was, &now) {
                            wrong.push(format!("{case}: SENDS NEWLY"));
                        }
                    }
                }
            }
        }
    }
    let newly = wrong.iter().filter(|w| w.ends_with("NEWLY")).count();
    let some: Vec<_> = wrong.iter().step_by(wrong.len() / 12 + 1).collect();
    assert!(
        wrong.is_empty(),
        "{}, {newly} send newly: {some:#?}",
        wrong.len()
    );
}

/// The cases of [`every_case`] with the defaults' shortcut moved onto each
/// of `keys` beside an own one on each of `own_keys`, read twice after that:
/// the own one keeps each press it had, and `more` checks the rest.
fn moved_beside(
    own_keys: &[&str],
    keys: &[&str],
    more: impl Fn(&Rig, &Plays) -> Option<String>,
) -> Vec<String> {
    let presses = [SIDES[0], SIDES[1], "ctrl+f12"];
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        let mut made = apart(platform, list, theirs, own);
        // The one library that takes a side.
        made.settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        for own_keys in own_keys {
            for keys in keys {
                let mut rig = written_on(&made, &[BEFORE], own_keys);
                let [theirs] = rig.plays(FOLLOWS, [BEFORE]);
                let [left, right, nothing] = rig.plays(WORK, presses);
                rig.store(|settings| moved_onto(settings, keys)).unwrap();
                for time in ["read", "read again"] {
                    rig.restart();
                    let case = format!("{name}, {keys} / {own_keys}, {time}");
                    let [now_left, now_right, _] = rig.plays(WORK, presses);
                    for (was, now) in [(&left, now_left), (&right, now_right)] {
                        if *was != nothing && now != *was {
                            wrong.push(format!("{case}: the own one lost a press"));
                        }
                    }
                    if list != "instruction_keys" {
                        wrong.extend(more(&rig, &theirs).map(|what| format!("{case}: {what}")));
                    }
                }
            }
        }
    }
    wrong
}

const SIDES: [&str; 2] = ["ctrl_left+f10", "ctrl_right+f10"];

/// A shortcut the defaults get on one side fires on either once it is read,
/// for everyone who follows them, also where a profile has one of its own
/// on that key. (An instruction shortcut keeps its side everywhere.)
#[test]
fn a_side_given_to_the_defaults_goes_beside_a_profile_s_own_shortcut() {
    let wrong = moved_beside(&[KEYS], &SIDES, |rig, theirs| {
        let of = |layer: &'static str| rig.plays(layer, SIDES).map(|now| (layer, now));
        let layers = [of(DEFAULT_PROFILE_ID), of(FOLLOWS)].concat();
        let gone = layers.iter().find(|(_, now)| now != theirs);
        gone.map(|(layer, _)| format!("a side is gone in {layer}"))
    });
    let some: Vec<_> = wrong.iter().step_by(wrong.len() / 12 + 1).collect();
    assert!(wrong.is_empty(), "{}: {some:#?}", wrong.len());
}

/// An own end shortcut on one side stays where the defaults' start shortcut
/// comes onto both: the profile starts by its own one there, and ends by it.
#[test]
fn an_own_end_on_one_side_stays_beside_the_defaults_start_on_either() {
    let wrong = moved_beside(&SIDES, &[KEYS], |_, _| None);
    let some: Vec<_> = wrong.iter().step_by(wrong.len() / 12 + 1).collect();
    assert!(wrong.is_empty(), "{}: {some:#?}", wrong.len());
}

/// So too where the two stand in different lists, in a file as the versions
/// before leave it: they take the side off the defaults' shortcut wherever
/// the defaults alone don't need it.
#[test]
fn a_file_with_a_side_on_one_of_two_lists_shortcuts_sends_nothing_newly() {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for lists in LISTS.map(|theirs| LISTS.map(|own| [theirs, own])).concat() {
            for (way, theirs, own) in WAYS.into_iter().take(2) {
                let made = apart_in(platform, lists, &[BEFORE], theirs, own);
                for own_keys in ["ctrl+f10", "ctrl_left+f10", "ctrl_right+f10"] {
                    let mut rig = written_on(&made, &["ctrl+f10"], own_keys);
                    let presses = ["ctrl_left+f10", "ctrl_right+f10"];
                    let was = rig.plays(WORK, presses);
                    for time in ["read", "read again"] {
                        rig.restart();
                        let now = rig.plays(WORK, presses);
                        if was.iter().zip(&now).any(|(was, now)| sends_newly(was, now)) {
                            wrong.push(format!(
                                "{platform:?}, {lists:?}, {way}, {own_keys}, {time}"
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}
