//! What the circles are called: the factory's in the order its picture is
//! read, everybody else's as they were.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::*;
use crate::end_keys::{EndChoice, EndKey};
use crate::end_steps::append_typed;
use crate::profile_layers::{propagate, set_default_values, Scope};
use crate::profiles::ProfileValues;
use crate::settings::testing::MemoryFile;
use crate::settings::{AppSettings, PostProcessMode};
use crate::workflow::change::apply;
use crate::workflow::complete::testing::{switched_off, switched_on};
use crate::workflow::complete::{is_marked, whole};
use crate::workflow::diagram::diagram;
use crate::workflow::edit::{bare, EditContext};
use crate::workflow::ends::ends_a_recording;
use crate::workflow::model::{Action, Exit, On, Step};
use crate::workflow::run::{next_due, step, Event, Position};
use crate::workflow::stored::{
    self, changed_checksum, changed_form, checksum, end_steps, lossless, settle,
    settle_after_change, stored_form, Source,
};
use crate::workflow::templates::Template;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::view::view;
use crate::workflow::{page, CheckContext};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];
const LIBRARIES: [KeyboardImplementation; 2] = [
    KeyboardImplementation::HandyKeys,
    KeyboardImplementation::Tauri,
];

/// Every system with every library, with completing off and on; the name is
/// the picture's.
fn each(mut check: impl FnMut(KeyPlatform, KeyboardImplementation, bool, &str)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = picture(platform, library);
            switched_off(|| check(platform, library, false, &name));
            switched_on(|| check(platform, library, true, &name));
        }
    }
}

fn facts(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// Whether the lists are changed here, whose checks are those of the system
/// the test runs on: each system's by its own builds.
fn is_here(platform: KeyPlatform) -> bool {
    platform == crate::settings::system_platform()
}

/// A new installation's settings.
fn new_installation(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let facts = facts(platform);
    let factory = serde_json::to_value(get_default_settings_for(&facts)).unwrap();
    let mut settings = crate::settings::loaded_for(&facts, factory);
    settings.keyboard_implementation = library;
    settle(&mut settings, platform, None);
    settings
}

/// `settings` of a file written on Linux with the factory's shortcuts of
/// `platform`.
fn with_factory_s_lists(settings: &mut AppSettings, platform: KeyPlatform) {
    let lists = Template::OneKeyTapPostProcesses.lists(platform);
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.start_keys = lists.start_keys;
    defaults.hold_keys = lists.hold_keys;
    defaults.end_keys = lists.end_keys;
    defaults.instruction_keys = lists.instruction_keys;
    propagate(settings);
}

fn values(settings: &AppSettings) -> &ProfileValues {
    settings.default_values.as_ref().unwrap()
}

fn stored_in(settings: &AppSettings) -> Value {
    values(settings).workflow.clone().unwrap()
}

fn read(stored: &Value) -> Workflow {
    Workflow::from_json(stored).unwrap()
}

/// What the lists of `values` make, numbered as before the factory's got the
/// numbers of its picture.
fn as_before(
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Workflow {
    from_lists(values, 300, platform, library).workflow
}

/// `settings` with `stored` for the defaults' workflow.
fn holding(mut settings: AppSettings, stored: Value) -> AppSettings {
    settings.default_values.as_mut().unwrap().workflow = Some(stored);
    settings
}

/// The settings holding the factory's workflow as the version before stored
/// it.
fn factory_of_before(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let settings = new_installation(platform, library);
    let sha256 = checksum(values(&settings), 300, platform, library);
    let before = as_before(values(&settings), platform, library);
    let stored = stored_form(&before, &sha256, true);
    holding(settings, stored)
}

/// What the app runs of the defaults, and where from.
fn runs(settings: &AppSettings, platform: KeyPlatform) -> (Workflow, Source) {
    let library = settings.keyboard_implementation;
    let (made, source) = stored::runs(
        values(settings),
        settings.hold_threshold_ms,
        platform,
        library,
    );
    (made.workflow, source)
}

/// Where each exit leaves and leads, by its event and the exits before it.
fn ways(workflow: &Workflow) -> BTreeMap<String, (u32, u32)> {
    let exits = workflow.exits.iter();
    exits
        .map(|exit| (exit.id.clone(), (exit.from, exit.to)))
        .collect()
}

/// The circles of `workflow` that completing made, in their order.
fn made_to_wait(workflow: &Workflow) -> Vec<u32> {
    let mark = workflow.extra.get(COMPLETE);
    let mut circles = mark.and_then(circles_of).unwrap_or_default();
    circles.sort_unstable();
    circles
}

#[test]
fn the_factory_s_circles_have_every_number_from_one_on_once() {
    let mut pictures = BTreeSet::new();
    each(|platform, library, complete, name| {
        pictures.insert(name.to_string());
        let settings = new_installation(platform, library);
        let numbered = read(&stored_in(&settings));
        let mut circles = numbered.circle_numbers();
        circles.sort_unstable();
        let count = circles.len() as u32;
        assert_eq!(circles, (0..count).collect::<Vec<_>>(), "{name}");
        // The first key leads to 1, and 2 stands before 3 in the picture.
        let first = numbered
            .exits_from(REST)
            .find(|exit| exit.on == On::Press)
            .unwrap();
        assert_eq!(first.to, 1, "{name}");
        let waits = made_to_wait(&numbered);
        let last = count - waits.len() as u32..count;
        assert_eq!(waits, last.collect::<Vec<_>>(), "{name}");
        assert_eq!(waits.is_empty(), !complete, "{name}");
        if complete {
            let read = read_as().get(name).map(Vec::len);
            assert_eq!(read, Some(circles.len() - 1), "{name}");
        }
        assert_eq!(runs(&settings, platform).1, Source::Stored, "{name}");
    });
    let file: BTreeSet<String> = read_as().keys().cloned().collect();
    assert_eq!(file, pictures);
}

#[test]
fn the_factory_s_circles_are_called_the_same_in_the_older_form() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let of = || read(&stored_in(&new_installation(platform, library)));
            let (older, complete) = (ways(&switched_off(of)), ways(&switched_on(of)));
            for (exit, (from, to)) in older {
                let now = complete[&exit];
                assert_eq!(now.0, from, "{platform:?} {library:?} {exit}");
                assert!(now.1 == to || to == REST, "{platform:?} {library:?} {exit}");
            }
        }
    }
}

/// The factory's pictures as the drawer's test of their numbers draws them
/// (`src/lib/workflowDiagram/readingOrder.test.ts`);
/// `DANYWHERE_WRITE_WORKFLOW_VIEWS=1` writes them anew.
#[test]
fn the_pictures_the_numbers_are_read_from_are_the_programs() {
    let mut pictures = serde_json::Map::new();
    each(|platform, library, complete, name| {
        if !complete {
            return;
        }
        let workflow = read(&stored_in(&new_installation(platform, library)));
        let drawn = serde_json::to_value(diagram(&workflow)).unwrap();
        let same = pictures.iter().find(|(_, before)| **before == drawn);
        let same = same.map(|(before, _)| json!({ "same_as": before }));
        pictures.insert(name.to_string(), same.unwrap_or(drawn));
    });
    let written = serde_json::to_string(&Value::Object(pictures)).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/lib/workflowDiagram/testdata/factoryPictures.json");
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::write(&path, &written).unwrap();
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == written,
        "{} is not what the program shows; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

/// Plays `rounds` times twelve events at random through both, whose circles
/// are the same by `number`; returns how many events did something.
fn play_alike(
    a: &Workflow,
    b: &Workflow,
    number: &BTreeMap<u32, u32>,
    random: &mut Numbers,
    rounds: usize,
) -> usize {
    let keys = |on: On| {
        let exits = a.exits.iter().filter(move |exit| exit.on == on);
        exits
            .filter_map(|exit| exit.keys.clone())
            .collect::<Vec<_>>()
    };
    let (presses, commands) = (keys(On::Press), keys(On::Command));
    let mut did = 0;
    for _ in 0..rounds {
        let (mut in_a, mut in_b, mut now) = (Position::rest(), Position::rest(), 1_000);
        for _ in 0..12 {
            now += 1 + random.below(150) as u64;
            let due = next_due(a, &in_a).filter(|due| *due <= now);
            now = due.unwrap_or(now);
            let down: Vec<String> = in_a.held.iter().map(|held| held.keys.clone()).collect();
            let event = match random.below(8) {
                _ if due.is_some() => Event::Tick,
                0 if !commands.is_empty() => {
                    Event::Command(&commands[random.below(commands.len())])
                }
                1..=4 if !down.is_empty() => Event::Release(&down[random.below(down.len())]),
                _ => Event::Press(&presses[random.below(presses.len())]),
            };
            let (ran_a, ran_b) = (step(a, &in_a, event, now), step(b, &in_b, event, now));
            let does = |taken: &[&Exit]| -> Vec<(Vec<Step>, Option<Value>)> {
                let exits = taken.iter();
                exits
                    .map(|exit| {
                        (
                            exit.steps.clone(),
                            exit.pieces.as_ref().map(|rule| json!(rule)),
                        )
                    })
                    .collect()
            };
            assert_eq!(does(&ran_a.taken), does(&ran_b.taken), "{event:?}");
            did += usize::from(!ran_a.taken.is_empty());
            (in_a, in_b) = (ran_a.position, ran_b.position);
            assert_eq!(number.get(&in_a.circle), Some(&in_b.circle), "{event:?}");
            assert_eq!(in_a.held, in_b.held, "{event:?}");
        }
    }
    did
}

/// The circle of `b` each one of `a` is, exit by exit.
fn circles(a: &Workflow, b: &Workflow) -> BTreeMap<u32, u32> {
    assert!(same_but_for_numbers(a, b));
    let both = a.exits.iter().zip(&b.exits);
    both.flat_map(|(a, b)| [(a.from, b.from), (a.to, b.to)])
        .collect()
}

#[test]
fn a_stored_factory_s_workflow_gets_the_new_numbers_once_and_does_the_same() {
    let mut random = Numbers(0x0819_2026);
    let mut did = 0;
    each(|platform, library, complete, name| {
        let mut settings = factory_of_before(platform, library);
        let before = read(&stored_in(&settings));
        let settled = settle(&mut settings, platform, None);
        let now = stored_in(&settings);
        assert!(settled.changed && lossless(&now), "{name}");
        assert_eq!(
            now,
            stored_in(&new_installation(platform, library)),
            "{name}"
        );
        // Nothing to bring back: nobody changed anything.
        assert!(settled.kept.layers["default"].earlier.is_none(), "{name}");
        assert!(
            !settle(&mut settings, platform, Some(&settled.kept)).changed,
            "{name}"
        );
        if !complete {
            let (before, now) = (bare(&before), bare(&read(&now)));
            let number = circles(&before, &now);
            assert!(number.iter().any(|(was, is)| was != is), "{name}");
            did += play_alike(&before, &now, &number, &mut random, 500);
        }
    });
    assert!(did > 10_000, "{did}");
    println!("{did} events did the same");
}

/// The folders of the settings files of each version since 0.8.0.
fn versions() -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let entries = std::fs::read_dir(folder).unwrap();
    let mut versions: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
    versions.retain(|path| path.join("settings_store.json").is_file());
    versions.sort();
    versions
}

fn file_of(version: &Path, name: &str) -> Value {
    let text = std::fs::read_to_string(version.join(name)).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["settings"].take()
}

/// What a person changes in the picture: a box taken away, a name, another
/// target, a state added, the steps of a box.
fn drawn_changes(workflow: &Workflow) -> Vec<(&'static str, Value)> {
    let exits = || workflow.exits.iter();
    // A start key whose release leaves the recording running.
    let runs_on = |first: &&Exit| {
        exits().find(|exit| exit.from == first.to && exit.on == On::Release && exit.to != REST)
    };
    let mut starts = exits().filter(|exit| exit.from == REST && exit.on == On::Press);
    let (first, led_on) = starts
        .find_map(|first| Some((first, runs_on(&first)?)))
        .unwrap();
    let ends_by_a_key = |exit: &&Exit| {
        let inserts = exit.steps.iter().any(|step| step.action == Action::Insert);
        exit.on == On::Press && inserts
    };
    let ends = exits().find(ends_by_a_key).unwrap();
    let highest = *workflow.circle_numbers().iter().max().unwrap();
    let mut steps = ends.steps.clone();
    steps.retain(|step| step.action != Action::TypeText);
    vec![
        (
            "name",
            json!({ "op": "set_circle_name", "circle": { "circle": highest }, "name": "Mine" }),
        ),
        (
            "box away",
            json!({ "op": "remove_exit", "exit": led_on.id }),
        ),
        (
            "target",
            json!({ "op": "set_target", "exit": first.id, "to": { "circle": led_on.to } }),
        ),
        (
            "state",
            json!({ "op": "several", "edits": [
            { "op": "add_exit", "from": { "circle": 0 }, "on": "press", "keys": "ctrl+f9", "to": { "new": 1 } },
            { "op": "add_exit", "from": { "new": 1 }, "on": "release", "keys": "ctrl+f9", "to": { "new": 2 } },
            { "op": "add_exit", "from": { "new": 2 }, "on": "press", "keys": "ctrl+f9", "to": { "new": 3 } },
            { "op": "add_exit", "from": { "new": 3 }, "on": "release", "keys": "ctrl+f9", "to": { "circle": 0 } },
        ] }),
        ),
        (
            "steps",
            json!({ "op": "set_steps_of_end", "exit": ends.id, "steps": steps }),
        ),
    ]
}

/// `workflow` after `change`, as an earlier version made it.
fn changed_before(
    workflow: &Workflow,
    change: &Value,
    values: &ProfileValues,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Workflow {
    let lists = from_lists(values, 300, platform, library);
    let context = EditContext {
        checks: CheckContext::new(platform, library),
        lists: &lists,
    };
    let change = serde_json::from_value(change.clone()).unwrap();
    let edited = switched_off(|| apply(workflow, &change, &context));
    edited
        .unwrap_or_else(|code| panic!("{change:?}: {code}"))
        .workflow
}

#[test]
fn a_workflow_a_person_drew_loads_as_it_was_from_the_files_of_every_version() {
    let (mut loaded, mut did) = (0, 0);
    let mut random = Numbers(0x0819_0447);
    for version in versions() {
        for platform in SYSTEMS {
            let mut settings =
                crate::settings::loaded_for(&facts(platform), file_of(&version, "defaults.json"));
            with_factory_s_lists(&mut settings, platform);
            settle(&mut settings, platform, None);
            let library = settings.keyboard_implementation;
            let library = match library {
                KeyboardImplementation::None => continue,
                library => library,
            };
            let hold_ms = settings.hold_threshold_ms;
            let before = as_before(values(&settings), platform, library);
            for (what, change) in drawn_changes(&before) {
                let at = format!("{} {platform:?} {what}", version.display());
                let drawn = changed_before(&before, &change, values(&settings), platform, library);
                let sha256 = changed_checksum(values(&settings), hold_ms, platform, library);
                let stored = changed_form(&drawn, &sha256, values(&settings));
                let file = holding(settings.clone(), stored.clone());
                let file = serde_json::to_value(&file).unwrap();
                for on in [false, true] {
                    let check = || {
                        let mut settings =
                            crate::settings::loaded_for(&facts(platform), file.clone());
                        settle(&mut settings, platform, None);
                        assert_eq!(stored_in(&settings), stored, "{at}");
                        let (runs, source) = runs(&settings, platform);
                        assert_eq!(source, Source::Stored, "{at}");
                        let was = bare(&drawn);
                        let kept = &bare(&runs).exits[..was.exits.len()];
                        // Completed, an exit into rest may lead through a
                        // state that waits; every other stays.
                        for (was, is) in was.exits.iter().zip(kept) {
                            assert_eq!((&was.id, was.from), (&is.id, is.from), "{at}");
                            assert!(was.to == is.to || (on && was.to == REST), "{at}");
                        }
                        if !on {
                            let same: BTreeMap<u32, u32> = was
                                .circle_numbers()
                                .into_iter()
                                .map(|nr| (nr, nr))
                                .collect();
                            did += play_alike(&was, &bare(&runs), &same, &mut random, 20);
                        }
                        loaded += 1;
                    };
                    match on {
                        true => switched_on(check),
                        false => switched_off(check),
                    }
                }
            }
        }
    }
    println!("{loaded} files loaded, {did} events did the same");
    assert!(loaded >= 200 && did > 5_000, "{loaded}, {did}");
}

#[test]
fn keys_of_ones_own_keep_the_numbers_their_file_has() {
    // The files of these versions hold a workflow, written on Linux, not
    // complete yet: what ran of it is the complete one, exit by exit, but for
    // the step that appends what was typed, which its lists make now.
    let unchanged = |now: &Value, was: &Value, at: &str| {
        // Left out of the comparison below, the step is looked for here: the
        // last one, once, at every end of a recording and at no other exit.
        for exit in &read(now).exits {
            let appends = |step: &Step| step.action == Action::AppendTyped;
            let found: Vec<bool> = exit.steps.iter().map(appends).collect();
            let once = found.iter().filter(|is| **is).count();
            match ends_a_recording(exit) {
                true => assert_eq!((once, found.last()), (1, Some(&true)), "{at}"),
                false => assert_eq!(once, 0, "{at}"),
            }
        }
        let [now, was] = [read(now), whole(&read(was))].map(|mut workflow| {
            let exits = workflow.exits.iter_mut();
            exits.for_each(|exit| append_typed(&mut exit.steps, false));
            workflow
        });
        assert_eq!(ways(&now), ways(&was), "{at}");
        assert!(now.exits == was.exits, "{at}");
    };
    let mut layers = 0;
    for version in versions() {
        let mut file = file_of(&version, "settings_store.json");
        // Off, the old switch would make the workflow a person's own.
        file["forward_typed_keys"] = true.into();
        let of = |values: &Value| values["workflow"].clone();
        if of(&file["default_values"]).is_null() {
            continue;
        }
        let platform = KeyPlatform::Linux;
        let mut settings = crate::settings::loaded_for(&facts(platform), file.clone());
        settle(&mut settings, platform, None);
        let at = version.display().to_string();
        unchanged(&stored_in(&settings), &of(&file["default_values"]), &at);
        for (index, profile) in settings.profiles.iter().enumerate() {
            let was = of(&file["profiles"][index]["values"]);
            if let (Some(now), false) = (&profile.values.workflow, was.is_null()) {
                unchanged(now, &was, &format!("{at}: {index}"));
                layers += 1;
            }
        }
    }
    assert!(layers >= 2, "{layers}");
}

/// The factory's lists but for the end shortcut ⌃Space, as an earlier version
/// stored them: numbered in its order.
#[test]
fn a_workflow_the_lists_say_keeps_the_numbers_it_was_stored_with() {
    each(|platform, library, _, name| {
        let mut settings = new_installation(platform, library);
        let defaults = settings.default_values.as_mut().unwrap();
        defaults.end_keys.push(EndKey {
            id: "mine".to_string(),
            shortcut: "ctrl+shift+f8".to_string(),
            ..EndKey::default()
        });
        let sha256 = checksum(defaults, 300, platform, library);
        let before = as_before(defaults, platform, library);
        let stored = stored_form(&before, &sha256, true);
        // Also in an order no version gave them.
        let turned: BTreeMap<u32, u32> = before
            .circle_numbers()
            .into_iter()
            .filter(|nr| *nr != REST)
            .map(|nr| (nr, 40 - nr))
            .collect();
        let turned = stored_form(&renumbered(&before, &turned), &sha256, true);
        for stored in [stored, turned] {
            let mut settings = holding(settings.clone(), stored.clone());
            settle(&mut settings, platform, None);
            assert_eq!(stored_in(&settings), stored, "{name}");
            let (runs, source) = runs(&settings, platform);
            assert_eq!(source, Source::Stored, "{name}");
            let was = ways(&read(&stored));
            for (exit, (from, _)) in ways(&runs) {
                assert!(was.get(&exit).is_none_or(|was| was.0 == from), "{name}");
            }
        }
    });
}

/// The exits of `before` that are still there in `now` under the same event
/// of the same circle, and those of them that lead elsewhere.
fn jumped(before: &Workflow, now: &Workflow, renamed: (&str, &str)) -> (usize, Vec<String>) {
    let key = |exit: &Exit| {
        let keys = exit.keys.clone().unwrap_or_default();
        if keys == renamed.0 {
            renamed.1.to_string()
        } else {
            keys
        }
    };
    let (mut same, mut jumped) = (0, Vec::new());
    for was in &before.exits {
        let mut exits = now.exits_from(was.from);
        match exits.find(|is| is.on == was.on && key(is) == key(was)) {
            Some(is) if is.to == was.to => same += 1,
            is => jumped.push(format!("{was:?} is {is:?}")),
        }
    }
    (same, jumped)
}

#[test]
fn a_key_renamed_moves_no_number_on_the_page_or_in_the_lists() {
    let (mut on_page, mut in_lists) = (0, 0);
    each(|platform, library, complete, name| {
        let settings = new_installation(platform, library);
        let before = read(&stored_in(&settings));
        let lists = ["start_keys", "hold_keys", "end_keys", "instruction_keys"];
        let as_json = serde_json::to_value(values(&settings)).unwrap();
        let mut keys = BTreeSet::new();
        for list in lists {
            for entry in as_json[list].as_array().unwrap() {
                keys.insert(entry["shortcut"].as_str().unwrap().to_string());
            }
        }
        for key in keys {
            for to in ["ctrl+shift+f7", "a", "z"] {
                if to.len() == 1 && library == KeyboardImplementation::Tauri {
                    continue;
                }
                let mut on_the_page = settings.clone();
                let change = json!({ "op": "rename_key", "from": key, "to": to });
                if page::edit(&mut on_the_page, &Scope::Defaults, &change, platform).is_ok() {
                    settle_after_change(&mut on_the_page, platform, None);
                    let now = read(&stored_in(&on_the_page));
                    let (same, jumped) = jumped(&before, &now, (&key, to));
                    assert!(jumped.is_empty(), "{name}, {key} to {to}: {jumped:#?}");
                    assert_eq!(same, before.exits.len());
                    on_page += 1;
                }
                let mut in_the_lists = settings.clone();
                let changes = lists.map(|list| {
                    let mut entries = as_json[list].clone();
                    for entry in entries.as_array_mut().unwrap() {
                        if entry["shortcut"] == *key {
                            entry["shortcut"] = json!(to);
                        }
                    }
                    (list, entries)
                });
                if !is_here(platform) || set_default_values(&mut in_the_lists, &changes).is_err() {
                    continue;
                }
                in_lists += 1;
                settle_after_change(&mut in_the_lists, platform, None);
                assert!(lossless(&stored_in(&in_the_lists)), "{name}");
                let now = read(&stored_in(&in_the_lists));
                // The lists make it anew: two keys now, where two combinations on
                // one main key shared a state that waits for it, so the commands
                // that leave the other one down get one of their own.
                let is_apart = |was: &Exit| {
                    let mut exits = now.exits_from(was.from);
                    let is = exits.find(|is| is.on == On::Command && is.keys == was.keys);
                    let to = is.map_or(was.to, |is| is.to);
                    was.on == On::Command && !before.circle_numbers().contains(&to)
                };
                let (apart, before): (Vec<Exit>, Vec<Exit>) =
                    before.exits.iter().cloned().partition(is_apart);
                let shared = complete && platform == KeyPlatform::Linux && key.ends_with("space");
                assert_eq!(apart.len(), if shared { 8 } else { 0 }, "{name}, {key}");
                let before = Workflow {
                    exits: before,
                    ..now.clone()
                };
                let (_, jumped) = jumped(&before, &now, (&key, to));
                assert!(jumped.is_empty(), "{name}, {key} is {to}: {jumped:#?}");
                // The very same is read from its file, and runs.
                let stored = stored_in(&in_the_lists);
                settle(&mut in_the_lists, platform, None);
                assert_eq!(stored_in(&in_the_lists), stored, "{name}");
                assert_eq!(runs(&in_the_lists, platform).1, Source::Stored);
                // Back again it is the factory's.
                let back = lists.map(|list| (list, as_json[list].clone()));
                set_default_values(&mut in_the_lists, &back).unwrap();
                settle_after_change(&mut in_the_lists, platform, None);
                assert_eq!(stored_in(&in_the_lists), stored_in(&settings), "{name}");
            }
        }
    });
    assert!(on_page > 20 && in_lists > 4, "{on_page}, {in_lists}");
}

/// "Change key" at one transition, then the button that gives its key to every
/// other one, and the same back again: the settings are the very ones they were,
/// so the workflow is the lists' again and takes the keys they get next.
#[test]
fn a_key_renamed_everywhere_and_back_leaves_the_settings_as_they_were() {
    let mut played = 0;
    each(|platform, library, _, name| {
        for template in [None, Some(Template::SeparateKeys)] {
            crate::settings::on_system(platform, || {
                let mut settings = new_installation(platform, library);
                if let Some(template) = template {
                    stored::apply_template(&mut settings, "default", template, platform).unwrap();
                    settle_after_change(&mut settings, platform, None);
                }
                let before = read(&stored_in(&settings));
                let presses = before.exits_from(REST).filter(|exit| exit.on == On::Press);
                for press in presses {
                    let key = press.keys.as_deref().unwrap();
                    let mut page = settings.clone();
                    for (from, to) in [(key, "f9"), ("f9", key)] {
                        for change in [
                            json!({ "op": "change_key", "exits": [press.id], "keys": to }),
                            json!({ "op": "rename_key", "from": from, "to": to }),
                        ] {
                            page::edit(&mut page, &Scope::Defaults, &change, platform)
                                .unwrap_or_else(|code| panic!("{name}, {change}: {code}"));
                            settle_after_change(&mut page, platform, None);
                        }
                        let same = stored_in(&page) == stored_in(&settings);
                        assert_eq!(same, to == key, "{name}, {template:?}: {from} is {to}");
                    }
                    let json = |settings: &AppSettings| serde_json::to_value(settings).unwrap();
                    assert!(
                        json(&page) == json(&settings),
                        "{name}, {template:?}: {key}"
                    );
                    played += 1;
                }
            });
        }
    });
    println!("{played} there and back");
    assert!(played >= 2 * 2 * 3 * 4, "{played}");
}

#[test]
fn a_shortcut_more_or_less_moves_no_number_and_a_new_state_gets_the_next() {
    each(|platform, library, _, name| {
        if !is_here(platform) {
            return;
        }
        let mut settings = new_installation(platform, library);
        let before = read(&stored_in(&settings));
        let highest = *before.circle_numbers().iter().max().unwrap();
        let mut holds = serde_json::to_value(&values(&settings).hold_keys).unwrap();
        holds.as_array_mut().unwrap().push(json!({
            "id": "mine", "shortcut": "ctrl+shift+f7", "post_processes": true,
        }));
        set_default_values(&mut settings, &[("hold_keys", holds)]).unwrap();
        settle_after_change(&mut settings, platform, None);
        let more = read(&stored_in(&settings));
        let is_new = |circle: &u32| !before.circle_numbers().contains(circle);
        let mut new: Vec<u32> = more.circle_numbers().into_iter().filter(is_new).collect();
        new.sort_unstable();
        assert!(!new.is_empty(), "{name}");
        let next: Vec<u32> = (highest + 1..).take(new.len()).collect();
        assert_eq!(new, next, "{name}");
        let (_, moved) = jumped(&before, &more, ("", ""));
        assert!(moved.is_empty(), "{name}: {moved:#?}");
        // Without the instruction shortcuts what is left stays as it is.
        set_default_values(&mut settings, &[("instruction_keys", json!([]))]).unwrap();
        settle_after_change(&mut settings, platform, None);
        let less = read(&stored_in(&settings));
        for exit in less.exits.iter().filter(|exit| exit.to != exit.from) {
            let mut before = more.exits_from(exit.from);
            let before = before.find(|was| was.on == exit.on && key_of(was) == key_of(exit));
            assert_eq!(before.map(|was| was.to), Some(exit.to), "{name}: {exit:?}");
        }
    });
}

#[test]
fn the_starting_picture_has_the_new_numbers_whatever_was_there() {
    each(|platform, library, _, name| {
        if !is_here(platform) {
            return;
        }
        let new = stored_in(&new_installation(platform, library));
        let mut settings = factory_of_before(platform, library);
        let before = read(&stored_in(&settings));
        let sha256 = changed_checksum(values(&settings), 300, platform, library);
        let (_, change) = drawn_changes(&before).remove(0);
        let drawn = changed_before(&before, &change, values(&settings), platform, library);
        settings = holding(
            settings.clone(),
            changed_form(&drawn, &sha256, values(&settings)),
        );
        settle(&mut settings, platform, None);
        assert!(!lossless(&stored_in(&settings)), "{name}");
        let factory = page::factory_values();
        page::start_over(&mut settings, &Scope::Defaults, &factory, platform).unwrap();
        settle_after_change(&mut settings, platform, None);
        assert_eq!(stored_in(&settings), new, "{name}");
    });
}

#[test]
fn a_state_kept_with_the_old_numbers_comes_back_with_the_new_ones() {
    each(|platform, library, _, name| {
        if !is_here(platform) {
            return;
        }
        let mut settings = factory_of_before(platform, library);
        let undo =
            stored::apply_template(&mut settings, "default", Template::SeparateKeys, platform)
                .unwrap();
        settle_after_change(&mut settings, platform, None);
        stored::undo_template(&mut settings, &undo).unwrap();
        settle_after_change(&mut settings, platform, None);
        let new = stored_in(&new_installation(platform, library));
        assert_eq!(stored_in(&settings), new, "{name}");
    });
}

#[test]
fn an_end_takes_the_same_steps_whichever_numbers_the_factory_s_had() {
    let mut told = 0;
    each(|platform, library, complete, name| {
        if complete {
            return;
        }
        let settings = new_installation(platform, library);
        let (mut old, new) = (settings.clone(), settings);
        let before = as_before(values(&old), platform, library);
        let numbered = in_reading_order(&before, platform, library);
        // One end otherwise, so that the ends are read from the workflow.
        let drawn = |workflow: &Workflow| {
            let (_, change) = drawn_changes(workflow).pop().unwrap();
            changed_before(workflow, &change, values(&new), platform, library)
        };
        let sha256 = changed_checksum(values(&new), 300, platform, library);
        let new = holding(
            new.clone(),
            changed_form(&drawn(&numbered), &sha256, values(&new)),
        );
        old = holding(
            old.clone(),
            changed_form(&drawn(&before), &sha256, values(&old)),
        );
        let ids = |list: &[EndKey]| list.iter().map(|end| end.id.clone()).collect::<Vec<_>>();
        let of = values(&new);
        let mut choices = vec![EndChoice::AsSpoken, EndChoice::InsertOnly];
        let starts = of.start_keys.iter().map(|start| start.id.clone());
        choices.extend(starts.map(EndChoice::Start));
        choices.extend(ids(&of.end_keys).into_iter().map(EndChoice::Key));
        choices.extend(ids(&of.hold_keys).into_iter().map(EndChoice::Held));
        choices.extend(
            ids(&of.instruction_keys)
                .into_iter()
                .map(EndChoice::Instruction),
        );
        for choice in &choices {
            for spoken in [false, true] {
                let steps = |settings: &AppSettings| {
                    end_steps(values(settings), choice, spoken, 300, platform, library)
                };
                assert_eq!(steps(&old), steps(&new), "{name} {choice:?} {spoken}");
                told += usize::from(steps(&new).is_some());
            }
        }
    });
    assert!(told > 6, "{told}");
}

#[test]
fn a_workflow_with_another_exit_isn_t_the_same_with_other_numbers() {
    let made = as_before(
        values(&new_installation(
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        )),
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(same_but_for_numbers(&made, &made));
    let change = |change: &dyn Fn(&mut Workflow)| {
        let mut other = made.clone();
        change(&mut other);
        assert!(!same_but_for_numbers(&made, &other));
        assert!(!same_but_for_numbers(&other, &made));
    };
    change(&|other| other.hold_ms += 1);
    change(&|other| other.exits[3].keys = Some("f9".to_string()));
    change(&|other| other.exits[3].steps.clear());
    // Two circles as one, one as two, and rest as another.
    change(&|other| {
        let to = other.exits[2].to;
        other.exits[0].to = to;
    });
    change(&|other| other.exits.last_mut().unwrap().to = 99);
    change(&|other| {
        for exit in &mut other.exits {
            for circle in [&mut exit.from, &mut exit.to] {
                *circle += 1;
            }
        }
    });
    change(&|other| {
        other.circle_names.insert(1, "Mine".to_string());
    });
    let never = PostProcessMode::Never;
    let mut values = page::factory_values();
    values.post_process_mode = never;
    let library = KeyboardImplementation::HandyKeys;
    let never = as_before(&values, KeyPlatform::Macos, library);
    assert!(!is_factory(&never, KeyPlatform::Macos, library));
}

/// `settings` with one more end shortcut, as a person has them who added one:
/// the lists say all of the workflow.
fn with_an_end_of_ones_own(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let mut settings = new_installation(platform, library);
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.end_keys.push(EndKey {
        id: "mine".to_string(),
        shortcut: "ctrl+shift+f8".to_string(),
        ..EndKey::default()
    });
    propagate(&mut settings);
    settle(&mut settings, platform, None);
    settings
}

#[test]
fn the_way_back_to_the_older_form_and_on_again_keeps_every_number() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = picture(platform, library);
            // Stored complete: by the lists, and drawn in the picture.
            let by_lists = switched_on(|| with_an_end_of_ones_own(platform, library));
            let drawn = switched_on(|| {
                let mut settings = new_installation(platform, library);
                let (_, change) = drawn_changes(&read(&stored_in(&settings))).remove(0);
                page::edit(&mut settings, &Scope::Defaults, &change, platform).unwrap();
                settle(&mut settings, platform, None);
                settings
            });
            assert!(lossless(&stored_in(&by_lists)) && !lossless(&stored_in(&drawn)));
            for settings in [by_lists, drawn] {
                let stored = stored_in(&settings);
                assert!(is_marked(&read(&stored)), "{name}");
                let mut back = settings.clone();
                let older = switched_off(|| {
                    settle(&mut back, platform, None);
                    let (older, source) = runs(&back, platform);
                    assert_eq!(source, Source::Stored, "{name}");
                    older
                });
                assert_eq!(stored_in(&back), stored, "{name}");
                let complete = ways(&read(&stored));
                for (exit, (from, to)) in ways(&older) {
                    let was = complete[&exit];
                    assert_eq!(was.0, from, "{name}: {exit}");
                    assert!(was.1 == to || to == REST, "{name}: {exit}");
                }
                switched_on(|| {
                    settle(&mut back, platform, None);
                    assert_eq!(stored_in(&back), stored, "{name}");
                    assert_eq!(ways(&runs(&back, platform).0), complete, "{name}");
                });
            }
        }
    }
}

#[test]
fn another_choice_when_to_post_process_moves_no_number() {
    let mut played = 0;
    each(|platform, library, _, name| {
        if !is_here(platform) {
            return;
        }
        let own = with_an_end_of_ones_own(platform, library);
        let mut drawn = new_installation(platform, library);
        let (_, change) = drawn_changes(&read(&stored_in(&drawn))).remove(0);
        page::edit(&mut drawn, &Scope::Defaults, &change, platform).unwrap();
        settle(&mut drawn, platform, None);
        for before in [new_installation(platform, library), own, drawn] {
            let memory = MemoryFile::holding(serde_json::to_value(&before).unwrap());
            let was = ways(&read(&stored_in(&crate::settings::load(&memory))));
            assert_eq!(was, ways(&read(&stored_in(&before))), "{name}");
            for mode in ["always", "never", "with_instruction_key"] {
                let changed = crate::settings::update(&memory, |settings| {
                    set_default_values(settings, &[("post_process_mode", json!(mode))])
                });
                let is = read(&stored_in(&crate::settings::load(&memory)));
                if let Err(refused) = changed {
                    // "Never" would take away the state the person named.
                    assert_eq!((mode, &*refused), ("never", "workflow-stays:default"));
                    assert_eq!(ways(&is), was, "{name} {mode}");
                    continue;
                }
                let mut presses = is.exits_from(REST).filter(|exit| exit.on == On::Press);
                assert_eq!(presses.next().unwrap().to, 1, "{name} {mode}");
                if mode != "never" {
                    // "Never" takes no spoken instruction: its states go.
                    assert_eq!(ways(&is), was, "{name} {mode}");
                }
                played += 1;
            }
        }
    });
    assert!(played >= 32, "{played}");
}

/// The window's picture of a new installation, where nobody has a settings
/// file yet, with the switch on: the very picture whose numbers
/// `readingOrder.test.ts` reads, on this system.
#[test]
fn a_start_without_a_settings_file_shows_the_picture_that_is_read_in_order() {
    let platform = crate::settings::system_platform();
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/lib/workflowDiagram/testdata/factoryPictures.json");
    let pictures: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    switched_on(|| {
        let settings = crate::settings::load(&MemoryFile::default());
        let shown = view(&settings, &Scope::Defaults, platform, false).unwrap();
        let name = picture(platform, settings.keyboard_implementation);
        let mut read = &pictures[&name];
        if let Some(same) = read["same_as"].as_str() {
            read = &pictures[same];
        }
        assert_eq!(
            &serde_json::to_value(shown.diagram).unwrap(),
            read,
            "{name}"
        );
    });
}

/// A settings file without a word of the shortcuts isn't a new
/// installation's: it reads as one from before the shortcuts of today, two
/// keys to hold and no spoken instruction, and its workflow is numbered as
/// any other.
#[test]
fn a_file_without_shortcuts_has_those_of_before_not_the_factory_s() {
    for platform in SYSTEMS {
        let library = KeyboardImplementation::HandyKeys;
        let settings = crate::settings::loaded_for(&facts(platform), json!({}));
        let made = as_before(values(&settings), platform, library);
        assert!(!is_factory(&made, platform, library), "{platform:?}");
        eprintln!("{platform:?} {:?}", ways(&made));
    }
}

fn called(settings: &AppSettings) -> BTreeMap<(u32, Vec<String>), BTreeSet<u32>> {
    drawn::testing::called(&read(&stored_in(settings)))
}

/// The states `after` calls otherwise than `before` did.
fn renamed_states(before: &AppSettings, after: &AppSettings) -> Vec<String> {
    let [before, after] = [before, after].map(|settings| read(&stored_in(settings)));
    drawn::testing::moved(&before, &after)
}

fn changed(settings: &AppSettings, change: &Value, platform: KeyPlatform) -> Option<AppSettings> {
    let mut settings = settings.clone();
    page::edit(&mut settings, &Scope::Defaults, change, platform).ok()?;
    settle_after_change(&mut settings, platform, None);
    Some(settings)
}

/// A click of the first try (user, 2026-12-28): the release out of state 1
/// taken away. That state is then drawn a second time, with its key up.
#[test]
fn a_box_taken_out_of_the_factory_s_workflow_moves_no_number_in_the_picture() {
    let (mut taken, mut wrong) = (0, Vec::new());
    each(|platform, library, on, name| {
        if library != KeyboardImplementation::HandyKeys {
            return;
        }
        let settings = new_installation(platform, library);
        for exit in &read(&stored_in(&settings)).exits {
            let change = json!({ "op": "remove_exit", "exit": exit.id });
            let Some(now) = changed(&settings, &change, platform) else {
                continue;
            };
            taken += 1;
            let moved = renamed_states(&settings, &now);
            if !moved.is_empty() {
                wrong.push(format!(
                    "{name} {on}, {} of {}: {moved:?}",
                    exit.id, exit.from
                ));
            }
        }
    });
    let count = wrong.len();
    assert!(
        wrong.is_empty(),
        "{count} of {taken}:\n{}",
        wrong.join("\n")
    );
    assert!(taken > 200, "{taken}");
}

/// Five changes one after the other, of every kind, each read from its file
/// again, with an undo and a state brought back.
#[test]
fn no_change_after_another_moves_a_number_in_the_picture() {
    let mut random = Numbers(819);
    let (mut changes, mut undone, mut noted, mut wrong) = (0, 0, 0, Vec::new());
    each(|platform, library, on, name| {
        if library != KeyboardImplementation::HandyKeys {
            return;
        }
        for chain in 0..12 {
            let mut settings = match chain % 2 {
                0 => new_installation(platform, library),
                _ => with_an_end_of_ones_own(platform, library),
            };
            let mut done = 0;
            for _ in 0..40 {
                let now = read(&stored_in(&settings));
                let exit = now.exits[random.below(now.exits.len())].clone();
                let circles = now.circle_numbers();
                let to = json!({ "circle": circles[random.below(circles.len())] });
                let from = json!({ "circle": exit.from });
                let change = match random.below(7) {
                    0..=2 => json!({ "op": "remove_exit", "exit": exit.id }),
                    3 => json!({ "op": "set_target", "exit": exit.id, "to": to }),
                    4 => json!({ "op": "add_exit", "from": from, "on": "press",
                        "keys": "ctrl+f9", "to": to }),
                    5 => json!({ "op": "rename_key", "from": exit.keys, "to": "ctrl+f7" }),
                    _ => json!({ "op": "several", "edits": [
                        { "op": "add_exit", "from": from, "on": "press",
                            "keys": "ctrl+f8", "to": { "new": 0 } },
                        { "op": "add_exit", "from": { "new": 0 }, "on": "release",
                            "keys": "ctrl+f8", "to": to },
                    ] }),
                };
                let mut next = settings.clone();
                let Ok(made) = page::edit(&mut next, &Scope::Defaults, &change, platform) else {
                    continue;
                };
                settle_after_change(&mut next, platform, None);
                changes += 1;
                done += 1;
                let at = format!("{name} {on} {chain}: {change}");
                let moved = renamed_states(&settings, &next);
                if !moved.is_empty() {
                    wrong.push(format!("{at}: {moved:?}"));
                }
                // The next start, and what runs.
                let file = serde_json::to_value(&next).unwrap();
                let mut read_again = crate::settings::loaded_for(&facts(platform), file);
                settle(&mut read_again, platform, None);
                assert_eq!(called(&read_again), called(&next), "read again, {at}");
                if stored_in(&next).get(drawn::DRAWN).is_some() {
                    noted += 1;
                    assert_eq!(runs(&next, platform).1, Source::Stored, "{at}");
                }
                if let Some(undo) = made.undo {
                    let mut back = next.clone();
                    if page::edit(&mut back, &Scope::Defaults, &undo, platform).is_ok() {
                        settle_after_change(&mut back, platform, None);
                        assert_eq!(called(&back), called(&settings), "undone, {at}");
                        undone += 1;
                    }
                }
                settings = next;
                if done == 5 {
                    break;
                }
            }
        }
    });
    println!("{changes} changes, {undone} undone, {noted} with numbers noted");
    let count = wrong.len();
    assert!(
        wrong.is_empty(),
        "{count} of {changes}:\n{}",
        wrong.join("\n")
    );
    assert!(
        changes > 300 && undone > 200 && noted > 20,
        "{changes}, {undone}, {noted}"
    );
}

/// A file with the numbers noted, read and written with the run by the rules
/// switched off and on again: the workflow in it stays as it is, runs, and its
/// circles are called the same.
#[test]
fn the_numbers_noted_stay_in_the_file_on_the_way_back_to_the_older_form() {
    let mut noted = 0;
    for platform in SYSTEMS {
        let library = KeyboardImplementation::HandyKeys;
        let factory = switched_on(|| new_installation(platform, library));
        let exits = read(&stored_in(&factory)).exits;
        let is = |from: u32, on: On| {
            let mut exits = exits.iter();
            exits.find(move |exit| exit.from == from && exit.on == on && (from > 0 || exit.to == 1))
        };
        let (start, end) = (is(0, On::Press).unwrap(), is(1, On::Release).unwrap());
        // Another key into the first state, with a release of its own there: the
        // state is drawn for each of the two, and keeps its number at the one
        // that was there.
        for key in 1..=9 {
            let keys = format!("ctrl+f{key}");
            let adds = |exit: &Exit| {
                json!({ "op": "add_exit", "from": { "circle": exit.from }, "on": exit.on,
                    "keys": keys, "to": { "circle": exit.to }, "steps": exit.steps, "like": exit.id })
            };
            let change = json!({ "op": "several", "edits": [adds(start), adds(end)] });
            let Some(settings) = switched_on(|| changed(&factory, &change, platform)) else {
                continue;
            };
            if stored_in(&settings).get(drawn::DRAWN).is_none() {
                continue;
            }
            noted += 1;
            let mut file = serde_json::to_value(&settings).unwrap();
            for on in [false, true] {
                let check = || {
                    let mut settings = crate::settings::loaded_for(&facts(platform), file.clone());
                    settle(&mut settings, platform, None);
                    assert_eq!(stored_in(&settings), stored_in_file(&file), "{on}");
                    let (runs, source) = runs(&settings, platform);
                    assert_eq!(source, Source::Stored, "{on} {keys}");
                    let states = diagram(&runs).states;
                    let first = &states[1];
                    assert_eq!((first.circle, first.number), (1, None), "{on} {keys}");
                    serde_json::to_value(&settings).unwrap()
                };
                file = match on {
                    true => switched_on(check),
                    false => switched_off(check),
                };
            }
            if let Some(to) = std::env::var_os("DUMP_819") {
                let name = format!("{platform:?}-{keys}.json");
                std::fs::write(Path::new(&to).join(name), file.to_string()).unwrap();
            }
        }
    }
    assert!(noted > 10, "{noted}");
}

fn stored_in_file(file: &Value) -> Value {
    file["default_values"]["workflow"].clone()
}

/// A state of a stored workflow that only commands lead to, as completing made
/// one for them before: a workflow a person changed keeps it, and the picture
/// shows it without a line into it.
#[test]
fn a_changed_workflow_keeps_the_state_only_commands_lead_to() {
    switched_on(|| {
        let platform = KeyPlatform::Linux;
        for library in LIBRARIES {
            let settings = new_installation(platform, library);
            let hold_ms = settings.hold_threshold_ms;
            let made = read(&stored_in(&settings));
            let [waits] = made_to_wait(&made)[..] else {
                panic!("{library:?}: {:?}", made_to_wait(&made));
            };
            let alone = made.free_circles().next().unwrap();
            let release = made.exits_from(waits).next().unwrap().clone();
            // The recordings in which the other hold key is down.
            let is_down = |circle: u32| {
                let mut exits = made.exits_from(circle);
                exits.any(|exit| exit.on == On::Release && exit.keys != release.keys)
            };
            let mut releases = made.exits.iter().filter(|exit| exit.on == On::Release);
            let other = releases.find(|exit| exit.keys != release.keys).unwrap();
            let mut before = made.clone();
            let mut led = 0;
            for exit in &mut before.exits {
                if exit.on == On::Command && exit.to == waits && is_down(exit.from) {
                    exit.to = alone;
                    led += 1;
                }
            }
            assert_eq!(led, 8, "{library:?}");
            before.exits.push(Exit {
                id: "x900".to_string(),
                from: alone,
                keys: other.keys.clone(),
                ..release.clone()
            });
            let mark = json!([waits, alone]);
            before.extra.insert(COMPLETE.to_string(), mark);

            let lists = from_lists(values(&settings), hold_ms, platform, library);
            let checks = CheckContext::new(platform, library);
            let context = EditContext {
                checks,
                lists: &lists,
            };
            let name =
                json!({ "op": "set_circle_name", "circle": { "circle": 3 }, "name": "Mine" });
            let name = serde_json::from_value(name).unwrap();
            let drawn = apply(&before, &name, &context).unwrap().workflow;
            assert_eq!(drawn.exits, before.exits, "{library:?}");
            let sha256 = changed_checksum(values(&settings), hold_ms, platform, library);
            let stored = changed_form(&drawn, &sha256, values(&settings));

            let mut settings = holding(settings, stored.clone());
            settle(&mut settings, platform, None);
            assert_eq!(stored_in(&settings), stored, "{library:?}");
            let (runs, source) = runs(&settings, platform);
            assert_eq!(source, Source::Stored, "{library:?}");
            assert_eq!(runs.exits, drawn.exits, "{library:?}");
            let picture = diagram(&runs);
            let at = picture.states.iter().position(|one| one.circle == alone);
            let at = at.map(|at| at as u32);
            assert!(at.is_some(), "{library:?}");
            let mut into = picture.transitions.iter();
            assert!(!into.any(|way| way.to == at), "{library:?}");
        }
    });
}
