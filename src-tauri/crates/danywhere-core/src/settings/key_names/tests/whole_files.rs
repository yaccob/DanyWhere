//! The renaming over whole settings files: random ones against a second
//! description of the keys, workflows an older app dropped, and the files
//! of the versions before, which hold no older name.

use super::*;
use crate::settings::migrations::loaded_keeping;
use crate::workflow::stored::{changed_that_runs, followed, of_layer};

const HOME: &str = "profile_1795300000002";

/// Numbers from a seed (a linear congruential generator), so that a failure
/// can be run again.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % end
    }

    fn one_of<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

/// What a stored name has to be called now, written down apart from
/// [`one_name`]: by what the library in use registered for it.
fn has_to_be(name: &str, platform: KeyPlatform, library: KeyboardImplementation) -> String {
    let handy = library == KeyboardImplementation::HandyKeys;
    let (mac, windows) = (
        platform == KeyPlatform::Macos,
        platform == KeyPlatform::Windows,
    );
    match name.to_lowercase().as_str() {
        "delete" if handy => "backspace",
        "delete" => "forwarddelete",
        "mediastop" if !handy => "stop",
        "mediaplaypause" if !handy && (mac || windows) => "playpause",
        "numpadenter" if !handy && mac => "keypadenter",
        "numpadenter" if !handy && windows => "enter",
        "numlock" if !handy && mac => "keypadclear",
        _ => name,
    }
    .to_string()
}

fn combination_has_to_be(
    combination: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> String {
    let parts = combination.split('+');
    parts
        .map(|part| has_to_be(part, platform, library))
        .collect::<Vec<_>>()
        .join("+")
}

/// The field that notes the numbers of a workflow's picture.
const DRAWN: &str = "drawn_numbers";

/// The number of each state in the picture of `workflow`, by its circle and
/// how many keys are down in it. Where the lists make the workflow, without
/// those that wait for a release: with a key by a name nobody could read they
/// waited for other keys.
fn states_called(workflow: &Value) -> std::collections::BTreeSet<(u32, usize, u32)> {
    let workflow = Workflow::from_json(workflow).unwrap();
    let states = crate::workflow::diagram::diagram(&workflow).states;
    let waits = match workflow.extra["from_lists"]["lossless"] == json!(true) {
        true => crate::workflow::complete::changing::waits(&workflow),
        false => Vec::new(),
    };
    let states = states.into_iter();
    let states = states.filter(|state| !waits.contains(&state.circle));
    let called = states.map(|state| {
        let number = state.number.unwrap_or(state.circle);
        (state.circle, state.held.len(), number)
    });
    called.collect()
}

/// Compares every value of `was` with the one of `is` at the same place:
/// the combinations are what they have to be, the note of a changed
/// workflow may differ, and nothing else does. Counts the renamed ones.
fn only_the_names_differ(
    at: &str,
    was: &Value,
    is: &Value,
    (platform, library): (KeyPlatform, KeyboardImplementation),
) -> usize {
    match (was, is) {
        (Value::Object(was), Value::Object(is)) => {
            // The names of the keys the numbers of a picture are noted for are
            // others too: what counts is that each state is called what it was.
            // More are shown than before: a key by an older name couldn't be read.
            if was.contains_key("exits") {
                let [was, is] = [was, is].map(|one| states_called(&Value::Object(one.clone())));
                assert!(was.is_subset(&is), "{at}: {was:?} is {is:?}");
            }
            let names = |map: &serde_json::Map<String, Value>| {
                map.keys()
                    .filter(|name| *name != DRAWN)
                    .cloned()
                    .collect::<std::collections::BTreeSet<_>>()
            };
            assert_eq!(names(was), names(is), "{at}");
            // One the lists make says what they say, and they are compared.
            let by_lists = was
                .get("from_lists")
                .is_some_and(|note| note["lossless"] == json!(true));
            if by_lists {
                assert_eq!(is["from_lists"]["lossless"], json!(true), "{at}");
                return 0;
            }
            was.iter()
                .filter(|(name, _)| *name != DRAWN)
                .map(|(name, was)| {
                    let at = format!("{at}/{name}");
                    if matches!(name.as_str(), "shortcut" | "current_binding" | "keys") {
                        let Some(keys) = was.as_str() else {
                            assert_eq!(*was, is[name], "{at}");
                            return 0;
                        };
                        let now = combination_has_to_be(keys, platform, library);
                        assert_eq!(is[name].as_str(), Some(now.as_str()), "{at}: {keys}");
                        return usize::from(now != keys);
                    }
                    if name == "from_lists" {
                        assert_eq!(was["lossless"], is[name]["lossless"], "{at}");
                        assert_eq!(was["names_check"], is[name]["names_check"], "{at}");
                        return 0;
                    }
                    only_the_names_differ(&at, was, &is[name], (platform, library))
                })
                .sum()
        }
        (Value::Array(was), Value::Array(is)) => {
            assert_eq!(was.len(), is.len(), "{at}");
            was.iter()
                .zip(is)
                .enumerate()
                .map(|(index, (was, is))| {
                    only_the_names_differ(&format!("{at}/{index}"), was, is, (platform, library))
                })
                .sum()
        }
        _ => {
            assert_eq!(was, is, "{at}");
            0
        }
    }
}

const MODIFIERS: [&str; 7] = [
    "ctrl",
    "super",
    "ctrl+shift",
    "ctrl+alt",
    "shift+super",
    "ctrl+shift+alt",
    "ctrl+alt+super",
];
const KEYS: [&str; 6] = ["delete", "Delete", "backspace", "f9", "k", "home"];
/// With the system's shortcuts alone: the browser's names.
const BROWSER_KEYS: [&str; 4] = ["numpadenter", "mediastop", "mediaplaypause", "numlock"];

/// A combination that isn't in `taken`, by what it is registered as.
fn free_combination(
    numbers: &mut Numbers,
    (platform, library): (KeyPlatform, KeyboardImplementation),
    taken: &mut Vec<String>,
) -> String {
    loop {
        let key = if library == KeyboardImplementation::Tauri && numbers.below(4) == 0 {
            numbers.one_of(&BROWSER_KEYS)
        } else {
            numbers.one_of(&KEYS)
        };
        let mut modifiers = numbers.one_of(&MODIFIERS).to_string();
        // handy-keys tells the sides apart.
        if library == KeyboardImplementation::HandyKeys && numbers.below(4) == 0 {
            modifiers = modifiers.replacen("ctrl", "ctrl_left", 1);
        }
        let combination = format!("{modifiers}+{key}");
        let now = combination_has_to_be(&combination, platform, library)
            .to_lowercase()
            .replace("_left", "");
        if !taken.contains(&now) {
            taken.push(now);
            return combination;
        }
    }
}

/// `values` with random combinations of its own in every list.
fn with_random_keys(values: &mut ProfileValues, mut keys: impl FnMut() -> String) {
    values.start_keys.push(StartKey {
        id: "random".to_string(),
        shortcut: keys(),
    });
    for list in [
        &mut values.hold_keys,
        &mut values.end_keys,
        &mut values.instruction_keys,
    ] {
        let mut key = list[0].clone();
        key.id = format!("{}_random", key.id);
        key.shortcut = keys();
        list.push(key);
    }
}

/// A person's change of the workflow of `layer`: another circle, there and
/// back, on two keys; whether the page takes it.
fn changed_by_a_person(
    settings: &mut AppSettings,
    layer: &str,
    platform: KeyPlatform,
    (there, back): (String, String),
) -> bool {
    let stored = of_layer(settings, layer).expect("a workflow");
    let exits = Workflow::from_json(stored).unwrap().exits;
    let mut ends = exits.iter().filter(|exit| {
        exit.from != REST
            && exit.on == On::Press
            && crate::workflow::complete::testing::rests(&exits, exit.to)
    });
    let end = ends.next().expect("an end").clone();
    let edits = vec![
        Edit::AddExit {
            from: Target::Circle(REST),
            on: On::Press,
            keys: Some(there),
            ms: None,
            to: Target::New(1),
            steps: vec![Step::of(Action::StartRecording)],
            like: None,
        },
        Edit::AddExit {
            from: Target::New(1),
            on: On::Press,
            keys: Some(back),
            ms: None,
            to: Target::Circle(REST),
            steps: end.steps.clone(),
            like: Some(end.id.clone()),
        },
    ];
    let taken = edit_layer(settings, layer, &Edit::Several { edits }, platform).is_ok();
    settle(settings, platform, None);
    taken
}

/// The changed workflow of `layer` that runs, as the registration asks.
fn runs_changed(settings: &AppSettings, layer: &str, platform: KeyPlatform) -> bool {
    let values = match settings.profiles.iter().find(|p| p.id == layer) {
        Some(profile) => profile.values.clone(),
        None => settings.default_values.clone().expect("the defaults"),
    };
    let values = followed(settings, values);
    changed_that_runs(
        &values,
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    )
    .is_some()
}

/// `settings` as a start stores them whatever the keys are called, with the
/// older names hidden from the renaming: what a read does to every
/// combination (an end's keys have no sides) is no part of these tests.
fn read_before(settings: &AppSettings, platform: KeyPlatform) -> AppSettings {
    let hidden = ["delete", "Delete"].iter().chain(&BROWSER_KEYS).zip(13..);
    let mut text = serde_json::to_string(settings).unwrap();
    for (name, number) in hidden.clone() {
        text = text.replace(&format!("+{name}\""), &format!("+f{number}\""));
    }
    let read = loaded_for(&facts(platform), serde_json::from_str(&text).unwrap());
    let mut text = serde_json::to_string(&read).unwrap();
    for (name, number) in hidden {
        text = text.replace(&format!("+f{number}\""), &format!("+{name}\""));
    }
    serde_json::from_str(&text).unwrap()
}

/// Settings with random keys in the defaults, in a profile with lists of
/// its own and in one that follows the defaults, some of whose workflows a
/// person changed; the layers changed.
fn random_settings(
    seed: u64,
    (platform, library): (KeyPlatform, KeyboardImplementation),
) -> (AppSettings, Vec<&'static str>) {
    let numbers = std::cell::RefCell::new(Numbers(seed));
    let taken = std::cell::RefCell::new(Vec::new());
    let keys = || {
        free_combination(
            &mut numbers.borrow_mut(),
            (platform, library),
            &mut taken.borrow_mut(),
        )
    };
    let mut settings = loaded_for(&facts(platform), json!({}));
    settings.keyboard_implementation = library;
    let mut defaults = ProfileValues::from_settings(&settings);
    defaults.workflow = None;
    with_random_keys(&mut defaults, keys);
    settings.start_keys = defaults.start_keys.clone();
    settings.hold_keys = defaults.hold_keys.clone();
    settings.end_keys = defaults.end_keys.clone();
    settings.instruction_keys = defaults.instruction_keys.clone();
    settings.workflow = None;
    settings.default_values = Some(defaults);
    let work = crate::profiles::profile_for_test(&settings, WORK, "Work", |values| {
        with_random_keys(values, keys)
    });
    let home = crate::profiles::profile_for_test(&settings, HOME, "Home", |_| {});
    settings.profiles = vec![work, home];
    settings.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    let mut settings = read_before(&settings, platform);
    settle(&mut settings, platform, None);
    let mut changed = Vec::new();
    for layer in [DEFAULT_PROFILE_ID, WORK, HOME] {
        let wanted = numbers.borrow_mut().below(3) > 0;
        if wanted && changed_by_a_person(&mut settings, layer, platform, (keys(), keys())) {
            changed.push(layer);
        }
    }
    (settings, changed)
}

#[test]
fn random_settings_come_through_with_nothing_but_the_names_changed() {
    let (mut files, mut renamed, mut workflows, mut untouched) = (0, 0, 0, 0);
    for seed in 0..40 {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let what = format!("{seed} {platform:?} {library:?}");
                let (before, changed) = random_settings(seed, (platform, library));
                let was = serde_json::to_value(&before).unwrap();
                let (after, written) = loaded_with_change(&facts(platform), was.clone());
                let is = serde_json::to_value(&after).unwrap();
                let names = only_the_names_differ(&what, &was, &is, (platform, library));
                assert_eq!(written, names > 0, "{what}");
                files += 1;
                renamed += names;
                untouched += usize::from(names == 0);
                for layer in [DEFAULT_PROFILE_ID, WORK, HOME] {
                    let theirs = |settings: &AppSettings| {
                        !lossless(of_layer(settings, layer).expect("a workflow"))
                    };
                    assert_eq!(theirs(&before), theirs(&after), "{what} {layer}");
                    if changed.contains(&layer) {
                        workflows += 1;
                        assert!(theirs(&after), "{what} {layer}");
                    }
                    assert!(
                        runs_changed(&after, layer, platform)
                            || !runs_changed(&before, layer, platform),
                        "{what} {layer}: it ran before"
                    );
                }
                let (again, written) = loaded_with_change(&facts(platform), is.clone());
                assert!(!written, "{what}: a second read");
                assert_eq!(serde_json::to_value(&again).unwrap(), is, "{what}");
            }
        }
    }
    assert!(renamed > files, "{renamed} names in {files} files");
    assert!(workflows > files, "{workflows} workflows in {files} files");
    println!("{files} files, {renamed} names, {workflows} workflows, {untouched} untouched");
}

/// `settings` as an app that knows no workflow writes them.
fn without_workflows(mut settings: Value) -> Value {
    let mut layers = vec![settings["default_values"].take()];
    layers.extend(settings["profiles"].as_array().cloned().unwrap());
    let mut layers = layers.into_iter().enumerate().map(|(index, mut layer)| {
        if let Some(own) = layer.get_mut("own").and_then(Value::as_array_mut) {
            own.retain(|field| field != "workflow");
        }
        let values = if index == 0 {
            &mut layer
        } else {
            &mut layer["values"]
        };
        values.as_object_mut().unwrap().remove("workflow");
        layer
    });
    settings["default_values"] = layers.next().unwrap();
    settings["profiles"] = layers.collect();
    settings.as_object_mut().unwrap().remove("workflow");
    settings
}

/// Up to 0.11 the app knew no workflow and dropped it from the settings; it
/// comes back from `workflows.json`, beside the same lists with the older
/// names, and in one read.
#[test]
fn a_changed_workflow_an_older_app_dropped_comes_back() {
    let mut workflows = 0;
    for seed in 0..20 {
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let what = format!("{seed} {platform:?} {library:?}");
                let (mut before, changed) = random_settings(seed, (platform, library));
                let kept = settle(&mut before, platform, None).kept;
                let dropped = without_workflows(serde_json::to_value(&before).unwrap());
                let (after, _, now) = loaded_keeping(&facts(platform), Some(dropped), Some(&kept));
                for layer in &changed {
                    let is = of_layer(&after, layer).expect("a workflow");
                    assert!(!lossless(is), "{what} {layer}: replaced by the lists'");
                    let was = of_layer(&before, layer).unwrap();
                    only_the_names_differ(&what, was, is, (platform, library));
                    workflows += 1;
                }
                let stored = serde_json::to_value(&after).unwrap();
                let (again, written, _) =
                    loaded_keeping(&facts(platform), Some(stored.clone()), Some(&now));
                assert!(!written, "{what}: a second read");
                assert_eq!(serde_json::to_value(&again).unwrap(), stored, "{what}");
            }
        }
    }
    assert!(workflows > 100, "{workflows}");
}

/// Settings of handy-keys whose only "delete" is one of the whole app's
/// shortcuts, with a workflow a person changed that has none, and what is
/// kept beside them.
fn one_key_outside_the_workflow(
    platform: KeyPlatform,
) -> (AppSettings, crate::workflow::stored::Kept) {
    let mut settings = loaded_for(&facts(platform), json!({}));
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settle(&mut settings, platform, None);
    let keys = ("ctrl+super+f9".to_string(), "ctrl+super+f8".to_string());
    assert!(changed_by_a_person(
        &mut settings,
        DEFAULT_PROFILE_ID,
        platform,
        keys
    ));
    let layers = settings.default_values.as_mut().unwrap();
    for bindings in [&mut settings.bindings, &mut layers.bindings] {
        if let Some(binding) = bindings.get_mut("remove_all_collected_context") {
            binding.current_binding = "ctrl+shift+delete".to_string();
        }
    }
    let kept = settle(&mut settings, platform, None).kept;
    (settings, kept)
}

#[test]
fn one_key_outside_the_workflow_leaves_the_changed_workflow_as_it_is() {
    for platform in SYSTEMS {
        let (before, kept) = one_key_outside_the_workflow(platform);
        let was = serde_json::to_value(&before).unwrap();
        let (after, written, now) =
            loaded_keeping(&facts(platform), Some(was.clone()), Some(&kept));
        assert!(written, "{platform:?}");
        let is = serde_json::to_value(&after).unwrap();
        let of = (platform, KeyboardImplementation::HandyKeys);
        assert!(only_the_names_differ("", &was, &is, of) > 0);
        assert_eq!(
            after.bindings["remove_all_collected_context"].current_binding,
            "ctrl+shift+backspace"
        );
        assert_eq!(was["workflow"], is["workflow"], "{platform:?}");
        assert!(!lossless(of_layer(&after, DEFAULT_PROFILE_ID).unwrap()));
        assert_eq!(kept, now, "{platform:?}: what is kept beside them");
        let dropped = without_workflows(was.clone());
        let (back, _, _) = loaded_keeping(&facts(platform), Some(dropped), Some(&kept));
        let back = of_layer(&back, DEFAULT_PROFILE_ID).unwrap();
        assert_eq!(&was["workflow"], back, "{platform:?}: after an older app");
    }
}

/// A file without an older name is left as it is, on every system.
#[test]
fn the_files_of_the_versions_before_stay_as_they_are() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../danywhere-storage/settings-files"
    );
    let mut files = 0;
    for version in std::fs::read_dir(folder).expect("the folder") {
        let file = version.unwrap().path().join("settings_store.json");
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let stored: Value = serde_json::from_str(&text).unwrap();
        for platform in SYSTEMS {
            let mut settings = loaded_for(&facts(platform), stored["settings"].clone());
            let before = serde_json::to_value(&settings).unwrap();
            let older = combinations(&settings)
                .iter()
                .any(|(_, keys)| keys.to_lowercase().split('+').any(|part| part == "delete"));
            assert!(!older, "{file:?}");
            assert!(!migrate(&mut settings, platform), "{file:?} {platform:?}");
            assert_eq!(serde_json::to_value(&settings).unwrap(), before, "{file:?}");
        }
        files += 1;
    }
    assert!(files >= 10, "{files}");
}
