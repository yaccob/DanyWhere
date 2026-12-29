//! Which keys hold a recording ([`super::super::registration`]'s
//! `holding_modifiers`), and how that goes with what a key's release does
//! ([`super::super::states::drives`]). That an instruction's key counts beside
//! the same ones as in today's flow is played with whole keys
//! (`transcription_coordinator/workflow_beside_held_tests.rs`).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use super::super::complete::whole;
use super::super::kept::make;
use super::super::registration::holding_modifiers;
use super::super::states::{drives, played, stays_down};
use super::super::templates::Template;
use super::super::{stored, without_recording, Action, Drives, On, Step, Workflow, REST};
use super::random_lists::{random_values, Numbers};
use super::view::settings_on;
use super::{ending, every_context, exit};
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{on_system, AppSettings, SystemFacts};

fn now(workflow: &Workflow) -> BTreeSet<String> {
    let modifiers = holding_modifiers(workflow).into_iter();
    modifiers
        .map(|modifiers| format!("{modifiers:?}"))
        .collect()
}

/// Every workflow of this kind, by its name; the same one once.
#[derive(Default)]
struct Found(BTreeMap<String, Workflow>, HashSet<String>);

impl Found {
    fn add(&mut self, name: String, workflow: Workflow) {
        if self.1.insert(workflow.to_json().to_string()) {
            self.0.insert(name, workflow);
        }
    }

    /// The workflow `values` run with in every context on `platform`, as it
    /// stands and with every release.
    fn of_values(&mut self, name: &str, values: &ProfileValues, platform: KeyPlatform) {
        let contexts = every_context().into_iter();
        for context in contexts.filter(|context| context.platform == platform) {
            let workflow = make(values, 300, platform, context.library).made.workflow;
            let name = format!("{name}, {context:?}");
            self.add(format!("{name}, whole"), whole(&workflow));
            self.add(name, workflow);
        }
    }

    fn of_settings(&mut self, name: &str, settings: &AppSettings, platform: KeyPlatform) {
        let defaults = crate::profiles::default_values(settings);
        self.of_values(name, &defaults, platform);
        for profile in &settings.profiles {
            let name = format!("{name}, {}", profile.id);
            self.of_values(&name, &profile.values, platform);
        }
    }
}

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

/// The settings of the templates on each system, and every kept settings file
/// as each reads it, by its name.
pub(crate) fn settings_of_templates_and_files() -> Vec<(String, AppSettings, KeyPlatform)> {
    let mut found = Vec::new();
    for platform in SYSTEMS {
        for template in Template::ALL {
            let settings = on_system(platform, || {
                let mut settings = settings_on(platform);
                stored::apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform)
                    .unwrap();
                stored::settle(&mut settings, platform, None);
                settings
            });
            found.push((format!("{template:?}"), settings, platform));
        }
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut files = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path().join("settings_store.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        files += 1;
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        for platform in SYSTEMS {
            let facts = SystemFacts {
                platform: Some(platform),
                ..SystemFacts::default()
            };
            let settings = crate::settings::loaded_for(&facts, file["settings"].clone());
            found.push((path.display().to_string(), settings, platform));
        }
    }
    assert!(files >= 9, "only {files} settings files");
    found
}

/// What each of them runs with.
fn templates_and_files() -> Found {
    let mut found = Found::default();
    for (name, settings, platform) in settings_of_templates_and_files() {
        found.of_settings(&name, &settings, platform);
    }
    found
}

/// The workflows of the page's tests, after each change made there by hand, as
/// they stand.
fn by_hand() -> BTreeMap<String, Workflow> {
    let platform = KeyPlatform::Macos;
    let of = |(name, settings): (String, AppSettings)| {
        let values = crate::profiles::default_values(&settings);
        let library = settings.keyboard_implementation;
        (name, make(&values, 300, platform, library).made.workflow)
    };
    let all = super::by_hand::settings_after_each_change();
    all.into_iter().map(of).collect()
}

/// The workflows of the rules' own examples.
fn of_the_rules() -> BTreeMap<String, Workflow> {
    let rules: serde_json::Value = serde_json::from_str(include_str!("rules_cases.json")).unwrap();
    let cases = rules["cases"].as_array().unwrap().iter();
    let mut found = BTreeMap::new();
    for case in cases.filter(|case| case["exits"].is_array()) {
        let mut workflow = Workflow::new(300).to_json();
        workflow["exits"] = case["exits"].clone();
        let name = case["workflow"].as_str().unwrap().to_string();
        found.insert(name, Workflow::from_json(&workflow).unwrap());
    }
    found
}

/// Every start of `workflow` whose key drives its recording though it doesn't
/// stay down, or drives it otherwise than its release played says.
fn torn(workflow: &Workflow) -> Vec<String> {
    let idle = without_recording(workflow);
    let starts = workflow
        .exits
        .iter()
        .filter(|exit| exit.on == On::Press && idle.contains(&exit.from))
        .filter(|exit| !idle.contains(&exit.to));
    let torn = starts.filter(|exit| {
        let does = played(workflow, &idle, exit);
        does != drives(workflow, &idle, exit)
            || does != Drives::Tapped && !stays_down(workflow, exit)
    });
    torn.map(|exit| exit.id.clone()).collect()
}

/// So asking first whether the key stays down changes no answer to how it
/// drives the recording: also with boxes gone and with any lists.
#[test]
fn a_key_whose_release_does_something_to_the_recording_stays_down() {
    let mut all: Vec<(String, Workflow)> = templates_and_files().0.into_iter().collect();
    all.extend(by_hand());
    all.extend(of_the_rules());
    let mut numbers = Numbers(862);
    for platform in SYSTEMS {
        let base = crate::profiles::default_values(&settings_on(platform));
        let library = crate::settings::KeyboardImplementation::HandyKeys;
        for nr in 0..100 {
            let mut values = random_values(&mut numbers, &base);
            values.workflow = None;
            let made = super::super::from_lists(&values, 300, platform, library);
            all.push((format!("{platform:?}, random {nr}"), made.workflow));
        }
    }
    for (name, workflow) in &all {
        assert_eq!(torn(workflow), Vec::<String>::new(), "{name}");
        // Without any one of its releases or hold times either.
        for gone in &workflow.exits {
            if !matches!(gone.on, On::Release | On::Time) {
                continue;
            }
            let mut without = workflow.clone();
            without.exits.retain(|exit| exit.id != gone.id);
            let what = format!("{name}, without {}", gone.id);
            assert_eq!(torn(&without), Vec::<String>::new(), "{what}");
        }
    }
}

/// Where the two answers have to differ: ⌃F1's release only leads on, or has no
/// box. It ends nothing, so that it counts at once and the recording runs on;
/// but until then ⌃ is down, and ⇥ beside it is ⌃⇥.
#[test]
fn a_key_whose_release_ends_nothing_is_down_all_the_same() {
    let starts = vec![Step::of(Action::StartRecording)];
    let mut workflow = Workflow::new(300);
    workflow.exits = vec![
        exit("starts", REST, On::Press, Some("ctrl+f1"), 1, starts),
        exit("up", 1, On::Release, Some("ctrl+f1"), 2, Vec::new()),
        exit("ends", 1, On::Press, Some("f2"), REST, ending()),
        exit("ends-later", 2, On::Press, Some("f2"), REST, ending()),
    ];
    for _ in 0..2 {
        let start = &workflow.exits[0];
        let idle = without_recording(&workflow);
        assert_eq!(drives(&workflow, &idle, start), Drives::Tapped);
        assert!(stays_down(&workflow, start));
        assert_eq!(now(&workflow).len(), 1);
        workflow.exits.retain(|exit| exit.id != "up");
    }
}
