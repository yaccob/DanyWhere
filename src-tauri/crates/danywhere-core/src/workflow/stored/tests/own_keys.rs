//! A profile's own shortcut against one of the defaults' that comes onto
//! its keys: the profile's wins in each of the four lists, whichever way
//! the defaults' came there (renamed on the page, set in the lists, in a
//! file from before, beside an imported profile), on every system.

use super::*;
use crate::end_keys::EndKey;
use crate::profile_layers::{set_default_values, set_profile_values, Scope};
use crate::settings::{LLMPrompt, PostProcessMode};
use crate::start_keys::StartKey;
use crate::workflow::edit::Edit;
use crate::workflow::run::{self, Event, Position};
use crate::workflow::{On, Origin, PiecesOverride, Step};

mod added_key;
mod at_random;
mod completed;
mod kept;
mod new_end_everywhere;

pub(super) const WORK: &str = "profile_1795300000001";
/// Follows the defaults in everything.
pub(super) const FOLLOWS: &str = "profile_1795300000002";
const THEIRS: &str = "theirs";
pub(super) const OWN: &str = "own";

/// The keys the defaults' shortcut has, and the profile's own.
const BEFORE: &str = "ctrl+f6";
const BEFORE_TOO: &str = "ctrl+f7";
const KEYS: &str = "ctrl+f10";

pub(super) fn start(id: &str, keys: &str) -> StartKey {
    StartKey {
        id: id.to_string(),
        shortcut: keys.to_string(),
    }
}

pub(super) fn end(id: &str, keys: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: keys.to_string(),
        ..EndKey::default()
    }
}

/// Settings on one system, changed and settled as `settings::update` does.
pub(super) struct Rig {
    pub settings: AppSettings,
    pub kept: Kept,
    pub platform: KeyPlatform,
}

/// What a press does: briefly twice and past the hold time, each at rest and
/// in a recording, which Ctrl+F1 ends if nothing before did. Per way the
/// exits taken: by which press, their steps and pieces.
type Plays = [Vec<(usize, Vec<Step>, Option<PiecesOverride>)>; 4];

/// Whether `now` sends a text to a language model where `was` didn't.
fn sends_newly(was: &Plays, now: &Plays) -> bool {
    let sending = [
        Action::PostProcess,
        Action::PostProcessWithInstruction,
        Action::StartInstruction,
        Action::CheckNames,
    ];
    let sends = |way: &[(usize, Vec<Step>, Option<PiecesOverride>)]| {
        let mut steps = way.iter().flat_map(|(_, steps, _)| steps);
        steps.any(|step| sending.contains(&step.action))
    };
    was.iter()
        .zip(now)
        .any(|(was, now)| sends(now) && !sends(was))
}

impl Rig {
    /// Defaults that start and end with Ctrl+Space and end with F1, so that
    /// a recording has another end, and two profiles that follow them.
    pub fn on(platform: KeyPlatform) -> Self {
        // The library is the platform's too, not that of the computer the
        // test runs on.
        let library = json!({
            "keyboard_implementation": KeyboardImplementation::factory_on(platform),
        });
        let mut settings = crate::settings::loaded_for(&facts(platform), library);
        for id in [WORK, FOLLOWS] {
            let values = settings.default_values.clone().unwrap();
            let profile = crate::profiles::Profile::new(id, id, values);
            settings.profiles.push(profile);
        }
        let mut rig = Self {
            settings,
            kept: Kept::default(),
            platform,
        };
        rig.store(|settings| {
            set_default_values(
                settings,
                &[
                    ("start_keys", json!([start("s", "ctrl+space")])),
                    ("hold_keys", json!([])),
                    (
                        "end_keys",
                        json!([end("e", "ctrl+space"), end("e1", "ctrl+f1")]),
                    ),
                    ("instruction_keys", json!([])),
                    (
                        "post_process_mode",
                        json!(PostProcessMode::WithInstructionKey),
                    ),
                ],
            )
        })
        .unwrap();
        // Nothing to bring back of before.
        rig.kept = Kept::default();
        rig.restart();
        rig
    }

    /// `change`, stored as `settings::update` stores one.
    pub fn store(
        &mut self,
        change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
    ) -> Result<(), String> {
        self.store_made(MadeBy::Changed, change)
    }

    pub fn store_made(
        &mut self,
        by: MadeBy,
        change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.settings.clone();
        change(&mut next)?;
        let _ = crate::profile_layers::route_flat(&mut next);
        let changed = crate::workflow::stored::changed_in(&self.settings, &next);
        keep_changed(&self.settings, &mut next, self.platform);
        let mut settled = settle_after_change(&mut next, self.platform, Some(&self.kept));
        note_changes(
            by,
            &self.settings,
            &next,
            &changed,
            &mut settled.kept,
            self.platform,
            1_798_000_000_000,
        );
        self.settings = next;
        self.kept = settled.kept;
        Ok(())
    }

    /// Changes the workflow of layer `id` as the page does; the undo.
    pub fn edit(&mut self, id: &str, edit: &Edit) -> Result<Option<Edit>, String> {
        let mut undo = None;
        let platform = self.platform;
        self.store(|settings| {
            let done = edit_layer(settings, id, edit, platform).map_err(|refused| refused.code)?;
            undo = done.undo;
            Ok(())
        })?;
        Ok(undo)
    }

    pub fn rename(&mut self, id: &str, from: &str, to: &str) -> Result<Option<Edit>, String> {
        let edit = Edit::RenameKey {
            from: from.to_string(),
            to: to.to_string(),
        };
        self.edit(id, &edit)
    }

    /// The file written and read again, as the next start does.
    pub fn restart(&mut self) {
        let stored = serde_json::to_value(&self.settings).unwrap();
        self.settings = crate::settings::loaded_for(&facts(self.platform), stored);
        let settled = settle(&mut self.settings, self.platform, Some(&self.kept));
        self.kept = settled.kept;
    }

    pub fn values(&self, id: &str) -> ProfileValues {
        layer(&self.settings, id)
    }

    /// The workflow that runs in layer `id`.
    pub fn runs(&self, id: &str) -> Made {
        let settings = &self.settings;
        let values = self.values(id);
        let library = settings.keyboard_implementation;
        runs(&values, settings.hold_threshold_ms, self.platform, library).0
    }

    /// What the exits on `keys` in layer `id` do that stand for an entry:
    /// the event, the entry, the steps and the pieces. A start out of
    /// another hold shortcut's secret recording is that one's.
    pub fn does(&self, id: &str, keys: &str) -> std::collections::BTreeSet<String> {
        let made = self.runs(id);
        let on_keys = made.workflow.exits.iter().filter(|exit| {
            exit.on != On::Command
                && exit
                    .keys
                    .as_deref()
                    .is_some_and(|other| crate::key_sides::identical_press(other, keys))
        });
        let discards = |exit: &&crate::workflow::Exit| {
            exit.steps.first().map(|step| &step.action) == Some(&Action::DiscardRecording)
        };
        on_keys
            .filter(|exit| !discards(exit))
            .filter_map(|exit| {
                let origin = made.origins.get(&exit.id)?;
                Some(format!(
                    "{:?} {origin:?} {} {:?}",
                    exit.on,
                    serde_json::to_string(&exit.steps).unwrap(),
                    exit.pieces
                ))
            })
            .collect()
    }

    /// [`does`](Self::does) by the entries of `list` alone, not by those of
    /// the list that stands beside it ([`with_companion`]).
    fn does_by(&self, id: &str, list: &str, keys: &str) -> std::collections::BTreeSet<String> {
        let by = match list {
            "start_keys" => "start_key:",
            "hold_keys" => "Held(",
            "end_keys" => "Key(",
            _ => "Instruct",
        };
        let mut does = self.does(id, keys);
        does.retain(|line| line.contains(by));
        does
    }

    /// What a press of each of `keys` does in layer `id`, by the run and so
    /// whichever entry has it.
    fn plays<const N: usize>(&self, id: &str, keys: [&str; N]) -> [Plays; N] {
        let workflow = self.runs(id).workflow;
        keys.map(|keys| {
            let ways: [&[(&str, u64)]; 4] = [
                &[(keys, 50), (keys, 50)],
                &[(keys, 5_000)],
                &[("ctrl+space", 50), (keys, 50), (keys, 50), ("ctrl+f1", 50)],
                &[("ctrl+space", 50), (keys, 5_000), ("ctrl+f1", 50)],
            ];
            ways.map(|way| {
                let (mut position, mut did) = (Position::rest(), Vec::new());
                for (nr, (pressed, ms)) in way.iter().enumerate() {
                    let at = nr as u64 * 10_000;
                    let events = [
                        (Event::Press(pressed), at),
                        (Event::Release(pressed), at + ms),
                    ];
                    for (event, now) in events {
                        let ran = run::step(&workflow, &position, event, now);
                        for exit in ran.taken {
                            did.push((nr, exit.steps.clone(), exit.pieces.clone()));
                        }
                        position = ran.position;
                    }
                }
                // The app in front gets the keys that were pressed, however
                // the entry writes them.
                let steps = did.iter_mut().flat_map(|(_, steps, _)| steps);
                for step in steps.filter(|step| step.action == Action::PassKey) {
                    step.key = None;
                }
                did
            })
        })
    }

    /// The ids of the entries of `list` in layer `id` on `keys`.
    fn on_keys(&self, id: &str, list: &str, keys: &str) -> Vec<String> {
        let values = serde_json::to_value(self.values(id)).unwrap();
        let entries = values[list].as_array().unwrap().iter();
        entries
            .filter(|entry| crate::key_sides::same_press(entry["shortcut"].as_str().unwrap(), keys))
            .map(|entry| entry["id"].as_str().unwrap().to_string())
            .collect()
    }
}

/// An entry of `list` with `treatment`'s values (a start shortcut has none).
fn entry(list: &str, id: &str, keys: &str, treatment: &dyn Fn(&mut EndKey)) -> Value {
    if list == "start_keys" {
        return json!(start(id, keys));
    }
    let mut end = end(id, keys);
    treatment(&mut end);
    json!(end)
}

/// `list` of `values` with `entry` at its end.
fn with(values: &ProfileValues, list: &str, entry: Value) -> Value {
    let mut list = serde_json::to_value(values).unwrap()[list].clone();
    list.as_array_mut().unwrap().push(entry);
    list
}

type Treatment = fn(&mut EndKey);

const MORE: &str = "more: ";

/// Each way two entries can differ in what they do with the text: the
/// defaults' and the profile's own. Where the own one sends or presses more,
/// its name says so ([`MORE`]).
const WAYS: [(&str, Treatment, Treatment); 7] = [
    (
        "own verbatim, theirs post-processes",
        |t| t.post_processes = true,
        |_| {},
    ),
    (
        "more: own post-processes, theirs verbatim",
        |_| {},
        |o| o.post_processes = true,
    ),
    (
        "a prompt of its own",
        |t| {
            t.post_processes = true;
            t.prompt_id = "their_prompt".to_string();
        },
        |o| {
            o.post_processes = true;
            o.prompt_id = "own_prompt".to_string();
        },
    ),
    (
        "theirs presses Return",
        |t| t.append_text = "{Enter}".to_string(),
        |_| {},
    ),
    (
        "more: own presses Return",
        |_| {},
        |o| o.append_text = "{Enter}".to_string(),
    ),
    (
        "theirs sends earlier dictations",
        |t| {
            t.post_processes = true;
            t.send_context = true;
        },
        |o| o.post_processes = true,
    ),
    (
        "more: theirs leaves the pieces out",
        |t| {
            t.post_processes = true;
            t.send_collected_context = false;
        },
        |o| o.post_processes = true,
    ),
];

/// `changes`, new entries on `keys` for a layer with `values`, with what
/// Linux wants beside the one of `list`: an end on a start shortcut's keys,
/// a hold shortcut on an instruction shortcut's.
fn with_companion(
    values: &ProfileValues,
    mut changes: Vec<(&'static str, Value)>,
    id: &str,
    keys: &str,
) -> Vec<(&'static str, Value)> {
    let beside = match changes[0].0 {
        "start_keys" => "end_keys",
        "instruction_keys" => "hold_keys",
        _ => return changes,
    };
    changes.insert(0, (beside, with(values, beside, json!(end(id, keys)))));
    changes
}

/// The defaults with an entry of `list` on [`BEFORE`] and the profile with
/// one of its own on [`KEYS`].
fn apart(platform: KeyPlatform, list: &'static str, theirs: Treatment, own: Treatment) -> Rig {
    apart_in(platform, [list, list], &[BEFORE], theirs, own)
}

/// [`apart`] with the defaults' entry in the first list, one on each of
/// `before`, and the profile's own in the second.
fn apart_in(
    platform: KeyPlatform,
    lists: [&'static str; 2],
    before: &[&str],
    theirs: Treatment,
    own: Treatment,
) -> Rig {
    let mut rig = Rig::on(platform);
    if lists.contains(&"instruction_keys") {
        // Another one, so that what a hold shortcut does after an
        // instruction doesn't go with theirs.
        rig.store(|settings| {
            let other = json!([end("other", "ctrl+f3")]);
            let changes = [("hold_keys", other.clone()), ("instruction_keys", other)];
            set_default_values(settings, &changes)
        })
        .unwrap();
    }
    let [list, own_list] = lists;
    for (nr, keys) in before.iter().enumerate() {
        let id = |id: &str| match nr {
            0 => id.to_string(),
            _ => format!("{id}_{nr}"),
        };
        let values = rig.values(DEFAULT_PROFILE_ID);
        let value = with(&values, list, entry(list, &id(THEIRS), keys, &theirs));
        let changes = with_companion(&values, vec![(list, value)], &id("beside_theirs"), keys);
        rig.store(|settings| set_default_values(settings, &changes))
            .unwrap();
    }
    let list = own_list;
    let value = with(&rig.values(WORK), list, entry(list, OWN, KEYS, &own));
    let changes = with_companion(&rig.values(WORK), vec![(list, value)], "beside_own", KEYS);
    rig.store(|settings| set_profile_values(settings, WORK, &changes))
        .unwrap();
    rig
}

/// Puts the defaults' entries on [`BEFORE`] onto [`KEYS`] in the lists, all
/// at once.
fn moved_in_the_lists(settings: &mut AppSettings) -> Result<(), String> {
    moved_onto(settings, KEYS)
}

/// [`moved_in_the_lists`], onto `keys`.
fn moved_onto(settings: &mut AppSettings, keys: &str) -> Result<(), String> {
    let values = serde_json::to_value(settings.default_values.as_ref().unwrap()).unwrap();
    let mut changes = Vec::new();
    for list in LISTS {
        let mut entries = values[list].clone();
        for entry in entries.as_array_mut().unwrap() {
            if entry["shortcut"] == BEFORE {
                entry["shortcut"] = json!(keys);
            }
        }
        changes.push((list, entries));
    }
    set_default_values(settings, &changes)
}

/// Every list, way and system, each with a name.
fn every_case() -> Vec<(String, KeyPlatform, &'static str, Treatment, Treatment)> {
    let mut cases = Vec::new();
    for platform in SYSTEMS {
        for list in LISTS {
            for (way, theirs, own) in WAYS {
                let name = format!("{platform:?}, {list}, {way}");
                cases.push((name, platform, list, theirs, own));
            }
        }
    }
    cases
}

/// The cases of [`every_case`] in which `after` leaves the profile's own
/// keys doing something else than before, or leaves them there twice.
fn changed_by(after: impl Fn(&mut Rig)) -> Vec<String> {
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        let mut rig = apart(platform, list, theirs, own);
        let before = rig.does(WORK, KEYS);
        assert!(!before.is_empty(), "{name}: the own entry does something");
        after(&mut rig);
        rig.restart();
        let now = rig.does(WORK, KEYS);
        if now != before {
            wrong.push(format!("{name}: does something else"));
        }
        if rig.on_keys(WORK, list, KEYS) != [OWN] {
            wrong.push(format!("{name}: not alone in its list"));
        }
    }
    wrong
}

#[test]
fn a_shortcut_of_the_defaults_renamed_on_the_page_leaves_the_profile_s_own_as_it_is() {
    let wrong = changed_by(|rig| {
        rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
        // The defaults themselves and who follows them have it there now.
        assert!(!rig.does(DEFAULT_PROFILE_ID, KEYS).is_empty());
        assert!(!rig.does(FOLLOWS, KEYS).is_empty());
    });
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

#[test]
fn a_shortcut_of_the_defaults_moved_in_the_lists_leaves_the_profile_s_own_as_it_is() {
    let wrong = changed_by(|rig| rig.store(moved_in_the_lists).unwrap());
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

#[test]
fn a_shortcut_added_to_the_defaults_leaves_the_profile_s_own_as_it_is() {
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        let mut rig = apart(platform, list, theirs, own);
        let before = rig.does(WORK, KEYS);
        let added = with(
            &rig.values(DEFAULT_PROFILE_ID),
            list,
            entry(list, "added", KEYS, &theirs),
        );
        let changes = with_companion(
            &rig.values(DEFAULT_PROFILE_ID),
            vec![(list, added)],
            "beside_added",
            KEYS,
        );
        rig.store(|settings| set_default_values(settings, &changes))
            .unwrap();
        if rig.does(WORK, KEYS) != before || rig.on_keys(WORK, list, KEYS) != [OWN] {
            wrong.push(name);
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// What a version before wrote: the defaults' entry comes first in the
/// profile's list, so its keys did what that one says. The own one has them
/// now, unless it would send or press more than the keys did until then.
#[test]
fn a_file_that_holds_both_on_one_key_gives_it_to_the_own_one_where_that_sends_nothing_new() {
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        let mut rig = apart(platform, list, theirs, own);
        let before = rig.does_by(WORK, list, KEYS);
        let mut stored = without_workflows(serde_json::to_value(&rig.settings).unwrap());
        for values in [
            "/default_values",
            "/profiles/0/values",
            "/profiles/1/values",
            "",
        ] {
            let values = stored.pointer_mut(values).unwrap();
            for list in LISTS {
                for entry in values[list].as_array_mut().unwrap() {
                    if entry["shortcut"] == BEFORE {
                        entry["shortcut"] = json!(KEYS);
                    }
                }
            }
        }
        // Read as from_lists reads the file's list: the first one counts.
        let values = serde_json::from_value(stored["profiles"][0]["values"].clone()).unwrap();
        let mut as_written = Rig {
            settings: rig.settings.clone(),
            kept: Kept::default(),
            platform,
        };
        as_written.settings.profiles[0].values = values;
        let did = as_written.does_by(WORK, list, KEYS);
        let expected = match name.contains(MORE) && list != "start_keys" {
            true => did,
            false => before,
        };
        rig.settings = crate::settings::loaded_for(&facts(platform), stored);
        for time in ["read", "read again", "read a third time"] {
            if rig.does_by(WORK, list, KEYS) != expected {
                wrong.push(format!("{name}, {time}"));
            }
            rig.restart();
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

#[test]
fn an_undo_of_the_renaming_brings_the_profile_s_other_key_back() {
    for platform in SYSTEMS {
        let mut rig = apart(platform, "end_keys", |t| t.post_processes = true, |_| {});
        let before = (rig.does(WORK, KEYS), rig.does(WORK, BEFORE));
        let undo = rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
        rig.restart();
        assert!(rig.does(WORK, BEFORE).is_empty(), "{platform:?}");
        rig.edit(DEFAULT_PROFILE_ID, &undo.unwrap()).unwrap();
        let after = (rig.does(WORK, KEYS), rig.does(WORK, BEFORE));
        assert_eq!(after, before, "{platform:?}");
    }
}

/// Where the profile holds one of the defaults' own entries changed, that
/// one is its own too.
#[test]
fn an_entry_of_the_defaults_the_profile_changed_wins_as_one_it_added() {
    for platform in SYSTEMS {
        let mut rig = Rig::on(platform);
        rig.store(|settings| {
            let mut ends = settings.default_values.clone().unwrap().end_keys;
            let mut second = end("second", BEFORE);
            second.post_processes = true;
            ends.push(second);
            set_default_values(settings, &[("end_keys", json!(ends))])
        })
        .unwrap();
        // The profile's version of F1 stands before the renamed one in the
        // lists, its version of the last one behind it.
        for (own, renamed) in [("e1", "second"), ("second", "e1")] {
            let mut rig = Rig {
                settings: rig.settings.clone(),
                kept: rig.kept.clone(),
                platform,
            };
            rig.store(|settings| {
                let mut ends = settings.profiles[0].values.end_keys.clone();
                let changed = ends.iter_mut().find(|end| end.id == own).unwrap();
                changed.shortcut = KEYS.to_string();
                changed.append_text = "own".to_string();
                set_profile_values(settings, WORK, &[("end_keys", json!(ends))])
            })
            .unwrap();
            let before = rig.does(WORK, KEYS);
            let from = if renamed == "e1" { "ctrl+f1" } else { BEFORE };
            rig.rename(DEFAULT_PROFILE_ID, from, KEYS).unwrap();
            assert_eq!(rig.does(WORK, KEYS), before, "{platform:?}, {own}");
        }
    }
}

// ---- What can't be settled -------------------------------------------------

/// The defaults with `theirs`, beside what they have, and the profile with
/// `own`: each a list and its entry.
fn with_entries(
    platform: KeyPlatform,
    theirs: &[(&'static str, Value)],
    own: &[(&'static str, Value)],
) -> Rig {
    onto(Rig::on(platform), theirs, own)
}

/// [`with_entries`] in `rig`.
fn onto(mut rig: Rig, theirs: &[(&'static str, Value)], own: &[(&'static str, Value)]) -> Rig {
    let together = |values: &ProfileValues, entries: &[(&'static str, Value)]| {
        let mut changes: BTreeMap<&'static str, Value> = BTreeMap::new();
        let before = serde_json::to_value(values).unwrap();
        for (list, entry) in entries {
            let list = changes
                .entry(*list)
                .or_insert_with(|| before[*list].clone());
            list.as_array_mut().unwrap().push(entry.clone());
        }
        changes.into_iter().collect::<Vec<_>>()
    };
    let changes = together(&rig.values(DEFAULT_PROFILE_ID), theirs);
    rig.store(|settings| set_default_values(settings, &changes))
        .unwrap();
    let changes = together(&rig.values(WORK), own);
    rig.store(|settings| set_profile_values(settings, WORK, &changes))
        .unwrap();
    rig
}

fn posts(id: &str, keys: &str) -> Value {
    entry("end_keys", id, keys, &|end| end.post_processes = true)
}

/// Renames the defaults' keys on the page, which goes in and leaves the
/// profile with all it had; the lists set as a whole (a template, an
/// earlier state) are stored as before.
fn stays_apart(mut rig: Rig, case: &str) {
    let case = format!("{:?}, {case}", rig.platform);
    let mut lists = Rig {
        settings: rig.settings.clone(),
        kept: rig.kept.clone(),
        platform: rig.platform,
    };
    let stored = lists.store(moved_in_the_lists);
    // An end on an instruction shortcut's keys was refused before, too.
    assert!(
        stored.is_ok()
            || stored == Err("conflict:instruction_key:own".to_string())
            || stored == Err("conflict:instruction_key:theirs".to_string()),
        "{case}: {stored:?}"
    );
    let was = rig.runs(WORK);
    rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
    assert!(
        same_shape(&was.workflow, &rig.runs(WORK).workflow),
        "{case}: the profile does something else"
    );
    assert!(!rig.does(DEFAULT_PROFILE_ID, KEYS).is_empty(), "{case}");
    assert!(!rig.does(FOLLOWS, KEYS).is_empty(), "{case}");
}

#[test]
fn keys_that_overlap_a_profile_s_only_partly_stay_out_of_it() {
    for platform in SYSTEMS {
        for list in ["end_keys", "hold_keys", "instruction_keys"] {
            let mut rig = Rig::on(platform);
            // The library that knows the two sides of a modifier.
            rig.settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
            rig.restart();
            let mut own = vec![(list, json!(end(OWN, "ctrl_left+f10")))];
            if list == "instruction_keys" {
                own.insert(0, ("hold_keys", json!(end("beside", "ctrl_left+f10"))));
            }
            let theirs = [
                ("start_keys", json!(start(THEIRS, BEFORE))),
                ("end_keys", posts("te", BEFORE)),
            ];
            let rig = onto(rig, &theirs, &own);
            stays_apart(rig, list);
        }
    }
}

#[test]
fn the_defaults_end_never_comes_onto_a_profile_s_own_instruction_shortcut_or_the_other_way() {
    for platform in SYSTEMS {
        for (theirs, own) in [
            ("end_keys", "instruction_keys"),
            ("instruction_keys", "end_keys"),
        ] {
            let beside = |list: &str, id: &str, keys: &str| {
                (list == "instruction_keys").then(|| ("hold_keys", json!(end(id, keys))))
            };
            let mut their = vec![(theirs, json!(end(THEIRS, BEFORE)))];
            their.extend(beside(theirs, "beside", BEFORE));
            let mut owned = vec![(own, json!(end(OWN, KEYS)))];
            owned.extend(beside(own, "beside_own", KEYS));
            let rig = with_entries(platform, &their, &owned);
            stays_apart(rig, theirs);
        }
    }
}

#[test]
fn the_defaults_end_never_comes_onto_a_profile_s_own_cancel() {
    for platform in SYSTEMS {
        let mut rig = with_entries(
            platform,
            &[("end_keys", json!(end(THEIRS, BEFORE)))],
            &[("end_keys", json!(end(OWN, "ctrl+f9")))],
        );
        rig.store(|settings| {
            let mut cancel = settings.profiles[0].values.bindings["cancel"].clone();
            cancel.current_binding = KEYS.to_string();
            let scope = Scope::Profile {
                id: WORK.to_string(),
            };
            crate::profile_layers::set_entry(settings, &scope, "bindings", "cancel", json!(cancel))
        })
        .unwrap();
        stays_apart(rig, "cancel");
    }
}

/// The own hold shortcut inserts what was said; a start and an end of the
/// defaults on its keys would have its short press begin a recording that
/// the next one sends.
#[test]
fn keys_of_a_profile_s_own_hold_shortcut_never_begin_to_send() {
    for platform in SYSTEMS {
        let rig = with_entries(
            platform,
            &[
                ("start_keys", json!(start(THEIRS, BEFORE))),
                ("end_keys", posts("te", BEFORE)),
            ],
            &[("hold_keys", json!(end(OWN, KEYS)))],
        );
        stays_apart(rig, "own hold");
    }
}

/// `--toggle-transcription` ends as a tap of the first start shortcut: on
/// the keys of an own end that post-processes it would begin to.
#[test]
fn the_plain_command_never_begins_to_send_by_a_profile_s_own_end() {
    for platform in SYSTEMS {
        let mut rig = Rig::on(platform);
        rig.store(|settings| {
            set_default_values(
                settings,
                &[
                    ("start_keys", json!([start(THEIRS, BEFORE)])),
                    ("end_keys", json!([end("te", BEFORE), end("e1", "ctrl+f1")])),
                ],
            )
        })
        .unwrap();
        let value = with(&rig.values(WORK), "end_keys", posts(OWN, KEYS));
        rig.store(|settings| set_profile_values(settings, WORK, &[("end_keys", value)]))
            .unwrap();
        stays_apart(rig, "command");
    }
}

/// What a profile added stays in its order, also while one of them covers
/// one of the defaults': after the undo its list is as it was.
#[test]
fn a_profile_s_own_shortcuts_keep_their_order_while_one_covers_the_defaults() {
    let on = SYSTEMS.into_iter().map(|platform| (platform, KEYS));
    // Linux's shortcuts know no sides.
    let on = on.chain([(SYSTEMS[0], "ctrl_left+f10")]);
    for (platform, keys) in on {
        let mut rig = apart(platform, "end_keys", |_| {}, |_| {});
        let mut ends = rig.values(WORK).end_keys;
        ends.insert(ends.len() - 1, end("own_before", "ctrl+f9"));
        rig.store(|settings| set_profile_values(settings, WORK, &[("end_keys", json!(ends))]))
            .unwrap();
        let was = rig.values(WORK).end_keys;
        let theirs = |keys: &str| {
            let mut ends = rig.values(DEFAULT_PROFILE_ID).end_keys;
            ends.iter_mut()
                .find(|end| end.id == THEIRS)
                .unwrap()
                .shortcut = keys.to_string();
            json!(ends)
        };
        for on in [theirs(keys), theirs(BEFORE)] {
            rig.store(|settings| set_default_values(settings, &[("end_keys", on)]))
                .unwrap();
            let own = rig.values(WORK).end_keys.into_iter().map(|end| end.id);
            let own: Vec<String> = own.filter(|id| id.starts_with("own")).collect();
            assert_eq!(own, ["own_before", OWN], "{platform:?}, {keys}");
        }
        assert_eq!(rig.values(WORK).end_keys, was, "{platform:?}, {keys}");
    }
}

/// The commands from outside go by the first start shortcut: the profile's
/// own stands where the defaults' stood, not a later one of theirs.
#[test]
fn an_own_start_shortcut_takes_the_place_of_the_defaults_first_one() {
    for platform in SYSTEMS {
        let mut rig = Rig::on(platform);
        let two = [("ctrl+f6", "first"), ("ctrl+space", "s")];
        let starts = two.map(|(keys, id)| start(id, keys));
        let ends = two.map(|(keys, id)| end(id, keys));
        let changes = [("start_keys", json!(starts)), ("end_keys", json!(ends))];
        rig.store(|settings| set_default_values(settings, &changes))
            .unwrap();
        let values = rig.values(WORK);
        let changes = [
            (
                "start_keys",
                with(&values, "start_keys", json!(start(OWN, KEYS))),
            ),
            (
                "end_keys",
                with(&values, "end_keys", json!(end("own_end", KEYS))),
            ),
        ];
        rig.store(|settings| set_profile_values(settings, WORK, &changes))
            .unwrap();
        rig.store(moved_in_the_lists).unwrap();
        let values = rig.values(WORK);
        let ids: Vec<&str> = values
            .start_keys
            .iter()
            .map(|key| key.id.as_str())
            .collect();
        assert_eq!(ids, [OWN, "s"], "{platform:?}");
        assert_eq!(values.end_keys[0].id, "own_end", "{platform:?}");
    }
}

// ---- Import, whole lists ---------------------------------------------------

/// The profile of `rig`, exported and imported in `into`; its id there.
fn imported(rig: &Rig, into: &mut Rig) -> String {
    // The prompts of [`WAYS`] exist on both sides: a file brings none that
    // its library doesn't hold.
    let with_prompts = |settings: &mut AppSettings| {
        for id in ["their_prompt", "own_prompt"] {
            settings.post_process_prompts.retain(|p| p.id != id);
            settings.post_process_prompts.push(LLMPrompt {
                id: id.to_string(),
                name: id.to_string(),
                prompt: format!("{id}: ${{output}}"),
            });
        }
    };
    let mut there = rig.settings.clone();
    with_prompts(&mut there);
    with_prompts(&mut into.settings);
    let text = crate::profile_transfer::export_text(&there, WORK, None).unwrap();
    let mut id = None;
    into.store(|settings| {
        let (mut profile, key) =
            crate::profile_transfer::read_import(&text, None).map_err(|e| format!("{e:?}"))?;
        let values = &mut profile.values;
        crate::profile_transfer::prepare_import_values(&text, values, settings);
        let done = crate::profile_transfer::apply_import(
            settings,
            profile,
            key,
            crate::profile_transfer::KeyConflictChoice::Keep,
            "Defaults",
            1_798_000_000_000,
        );
        id = done.profile.map(|profile| profile.id);
        Ok(())
    })
    .unwrap();
    id.unwrap()
}

/// Exported after the renaming, wherever the defaults' shortcut is where it
/// is imported; and a file of before, which holds both: there the first
/// counted, and nothing is sent or pressed that wasn't.
#[test]
fn an_imported_profile_keeps_its_own_shortcut_and_sends_nothing_new() {
    let mut wrong = Vec::new();
    for (name, platform, list, theirs, own) in every_case() {
        // The import asks nothing of the platform.
        if platform != crate::settings::system_platform() {
            continue;
        }
        for here in [KEYS, BEFORE, "ctrl+f9"] {
            let case = format!("{name}, here on {here}");
            let mut into = apart(platform, list, theirs, |_| {});
            into.store(|settings| {
                settings.profiles.retain(|profile| profile.id != WORK);
                Ok(())
            })
            .unwrap();
            into.rename(DEFAULT_PROFILE_ID, BEFORE, here).ok();
            let mut rig = apart(platform, list, theirs, own);
            let before = rig.does_by(WORK, list, KEYS);
            rig.store(moved_in_the_lists).unwrap();
            let id = imported(&rig, &mut into);
            if into.does_by(&id, list, KEYS) != before {
                wrong.push(format!("{case}: not its own"));
            }
            // The file of before: the defaults' one first, on the same keys.
            let mut old = apart(platform, list, theirs, own);
            let mut values = serde_json::to_value(old.values(WORK)).unwrap();
            for list in LISTS {
                for entry in values[list].as_array_mut().unwrap() {
                    if entry["shortcut"] == BEFORE {
                        entry["shortcut"] = json!(KEYS);
                    }
                }
            }
            old.settings.profiles[0].values = serde_json::from_value(values).unwrap();
            let did = old.does_by(WORK, list, KEYS);
            let id = imported(&old, &mut into);
            let does = into.does_by(&id, list, KEYS);
            if does != did && (does != before || name.contains(MORE) && list != "start_keys") {
                wrong.push(format!("{case}: a file of before"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}

/// A template gives a profile lists of its own: what they don't hold isn't
/// there, nor what the profile's own shortcut had covered till then.
#[test]
fn whole_lists_given_to_a_profile_bring_nothing_its_own_shortcut_covered() {
    for platform in SYSTEMS {
        let mut rig = apart(platform, "end_keys", |t| t.post_processes = true, |_| {});
        rig.rename(DEFAULT_PROFILE_ID, BEFORE, KEYS).unwrap();
        rig.store(|settings| {
            let ends = json!([end("e", "ctrl+space")]);
            set_profile_values(settings, WORK, &[("end_keys", ends)])
        })
        .unwrap();
        assert!(rig.does(WORK, KEYS).is_empty(), "{platform:?}");
    }
}
