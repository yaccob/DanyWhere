//! Every box of a workflow the app makes or has stored runs: the factory's on
//! every system, every template's, every kept settings file's, and the layer of
//! the file `DANYWHERE_TEST_LAYER` names, where it names one. A box whose event
//! never happens lacks nothing.

use std::path::Path;

use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::{default_values, values_of, ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{loaded_for, AppSettings, KeyboardImplementation, SystemFacts};
use crate::workflow::from_lists::Made;
use crate::workflow::stored::{apply_template, runnable, runs as what_runs, settle};
use crate::workflow::templates::Template;

/// The systems a template can be applied for here: it takes the keys the
/// system it runs on takes.
pub(super) fn systems() -> Vec<KeyPlatform> {
    match crate::settings::system_platform() {
        KeyPlatform::Linux => vec![KeyPlatform::Linux],
        _ => vec![KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux],
    }
}

pub(super) fn facts(platform: KeyPlatform) -> SystemFacts {
    SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    }
}

/// How many boxes were looked at, and what those lack that don't run: the
/// state they leave and what is missing, without a key's name.
#[derive(Default)]
struct Seen {
    workflows: usize,
    boxes: usize,
    never: usize,
    lacking: Vec<String>,
}

impl Seen {
    fn layer(&mut self, what: &str, values: &ProfileValues, hold: u64, platform: KeyPlatform) {
        for library in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            let (made, _) = what_runs(values, hold, platform, library);
            self.workflows += 1;
            self.boxes += made.workflow.exits.len();
            // What is asked is how the boxes go together: a file is read with
            // the keys of other systems too.
            let found = runnable(&Made {
                not_carried_out: Stopped::new(),
                ..made.clone()
            });
            assert_eq!(found.other_keys, [], "{what} {platform:?}");
            for one in found.not_running() {
                if matches!(one.lacks[..], [Lacks::NeverHappens | Lacks::NobodyComes]) {
                    self.never += 1;
                    continue;
                }
                let (state, down) = (one.state, one.down.len());
                let lacks: Vec<String> = one.lacks.iter().map(without_keys).collect();
                let line = format!(
                    "{what} {platform:?} {library:?}: a box out of {state}, {down} down: {lacks:?}"
                );
                self.lacking.push(line);
            }
        }
    }

    fn settings(&mut self, what: &str, settings: &AppSettings, platform: KeyPlatform) {
        let hold = settings.hold_threshold_ms;
        self.layer(what, &default_values(settings), hold, platform);
        for profile in &settings.profiles {
            if let Some(values) = values_of(settings, &profile.id) {
                self.layer(what, &values, hold, platform);
            }
        }
    }

    /// Says what was found, and that every box runs.
    fn all_run(self, what: &str, at_least: usize) {
        println!(
            "K1 {what}: {} workflows, {} boxes, {} never happen, {} lack something",
            self.workflows,
            self.boxes,
            self.never,
            self.lacking.len()
        );
        assert!(self.boxes >= at_least, "{} boxes", self.boxes);
        let first: Vec<&String> = self.lacking.iter().take(12).collect();
        assert!(first.is_empty(), "{first:#?}");
    }
}

fn without_keys(lacks: &Lacks) -> String {
    match lacks {
        Lacks::Release { keys, state } => format!("{} releases in {state}", keys.len()),
        other => format!("{other:?}"),
    }
}

#[test]
fn every_box_of_the_factory_and_of_every_template_runs() {
    let mut seen = Seen::default();
    for platform in systems() {
        let settings = loaded_for(&facts(platform), serde_json::json!({}));
        seen.settings("the factory", &settings, platform);
        for template in Template::ALL {
            let mut settings = settings.clone();
            apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform)
                .unwrap_or_else(|refused| panic!("{template:?} {platform:?}: {refused:?}"));
            settle(&mut settings, platform, None);
            seen.settings(&format!("{template:?}"), &settings, platform);
        }
    }
    seen.all_run("factory and templates", 100);
}

// That every box runs says little unless one missing is found: without the
// release of an end's key, that end waits for ever.
#[test]
fn without_a_release_after_an_end_not_every_box_of_the_factory_runs() {
    let mut taken = 0;
    for platform in systems() {
        let settings = loaded_for(&facts(platform), serde_json::json!({}));
        let library = KeyboardImplementation::HandyKeys;
        let (made, _) = what_runs(&default_values(&settings), 300, platform, library);
        let idle = crate::workflow::without_recording(&made.workflow);
        for (at, exit) in made.workflow.exits.iter().enumerate() {
            if exit.on != On::Release || !idle.contains(&exit.from) {
                continue;
            }
            let mut without = made.workflow.clone();
            without.exits.remove(at);
            let found = Runnable::of(&without);
            let mut lacks = found.not_running().iter().flat_map(|one| &one.lacks);
            let state = exit.from;
            let missing = |lacks: &Lacks| match lacks {
                Lacks::Release { state: at, .. } | Lacks::WayToRest { state: at } => *at == state,
                _ => false,
            };
            assert!(lacks.any(missing), "{platform:?}: a release out of {state}");
            taken += 1;
        }
    }
    assert!(taken > 0, "the factory's ends have releases");
}

#[test]
fn every_box_of_every_kept_settings_file_runs() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut seen = Seen::default();
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path().join("settings_store.json");
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        let folder = path.parent().unwrap().file_name().unwrap();
        for platform in systems() {
            let settings = loaded_for(&facts(platform), stored["settings"].clone());
            seen.settings(&folder.to_string_lossy(), &settings, platform);
        }
    }
    seen.all_run("settings files", 1000);
}

/// The values and the hold time of the layer in the file named, if one is.
pub(super) fn layer_named() -> Option<(ProfileValues, u64)> {
    let path = std::env::var("DANYWHERE_TEST_LAYER").ok()?;
    let text = std::fs::read_to_string(path).expect("the layer's file");
    let own: serde_json::Value = serde_json::from_str(&text).expect("its JSON");
    let settings = loaded_for(&facts(KeyPlatform::Macos), serde_json::json!({}));
    let mut values = serde_json::to_value(default_values(&settings)).unwrap();
    for (field, value) in own["values"].as_object().expect("its values") {
        values[field] = value.clone();
    }
    values["workflow"] = own["workflow"].clone();
    let values: ProfileValues = serde_json::from_value(values).unwrap();
    Some((values, own["hold_threshold_ms"].as_u64().unwrap()))
}

#[test]
fn every_box_of_the_layer_in_the_file_named_runs() {
    let Some((values, hold)) = layer_named() else {
        return;
    };
    let library = KeyboardImplementation::HandyKeys;
    let (made, source) = what_runs(&values, hold, KeyPlatform::Macos, library);
    let begun = std::time::Instant::now();
    let found = Runnable::of(&made.workflow);
    println!(
        "K1 the file's: {source:?}, {} boxes, {} arrivals, {:?} in this build",
        made.workflow.exits.len(),
        found.arrivals(),
        begun.elapsed()
    );
    let mut seen = Seen::default();
    seen.layer("the file's", &values, hold, KeyPlatform::Macos);
    seen.all_run("the file's", 100);
}
