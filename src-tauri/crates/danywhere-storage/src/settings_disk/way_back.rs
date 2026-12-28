//! The way back through the files on the disk: a run in which the workflow's
//! rules decide stores workflows complete, in the settings file and in
//! `workflows.json` beside it; the next run, in which the coordinator
//! decides, has what it would have if it had stored them itself, and so has
//! the file once a person changes something there. What the coordinator then
//! plays is compared in the core
//! (`transcription_coordinator/side_by_side/way_back.rs`).

use danywhere_core::profiles::{profile_for_test, DEFAULT_PROFILE_ID};
use danywhere_core::settings::{self, AppSettings};
use danywhere_core::transcription_coordinator::DecidedBy::{self, Coordinator, Rules};
use danywhere_core::workflow::complete::COMPLETE;
use danywhere_core::workflow::edit::{Edit, Target};
use danywhere_core::workflow::{make, stored, Exit, Workflow};
use serde_json::Value;
use tempfile::TempDir;

use super::SettingsDisk;

const WORK: &str = "work";
const LAYERS: [&str; 2] = [DEFAULT_PROFILE_ID, WORK];

/// One run of the app on `folder` in which `who` decides.
fn run<T>(folder: &TempDir, who: DecidedBy, body: impl FnOnce(&SettingsDisk) -> T) -> T {
    who.while_it_decides(|| {
        let disk = SettingsDisk::open(folder.path().join("settings_store.json"));
        let done = body(&disk);
        disk.finish().unwrap();
        done
    })
}

/// A change on the page "Workflow" in `layer`.
fn change(disk: &SettingsDisk, layer: &str, edit: &Edit) {
    let platform = settings::system_platform();
    settings::update(disk, |settings| {
        let done = stored::edit_layer(settings, layer, edit, platform);
        done.map(|_| ()).map_err(|refused| refused.to_string())
    })
    .unwrap();
}

/// A person names the recording's state, in the defaults and in a profile,
/// which has a workflow of its own from then on.
fn names_a_state(disk: &SettingsDisk) {
    settings::load(disk);
    settings::update(disk, |settings| {
        let work = profile_for_test(settings, WORK, "Work", |_| {});
        settings.profiles.push(work);
        Ok(())
    })
    .unwrap();
    for (layer, name) in LAYERS.into_iter().zip(["Speaking", "Speaking at work"]) {
        let circle = Target::Circle(1);
        let name = Some(name.to_string());
        change(disk, layer, &Edit::SetCircleName { circle, name });
    }
}

/// What the page has and what a dictation runs by in `layer`.
fn in_use(settings: &AppSettings, layer: &str) -> (Workflow, Vec<Exit>) {
    let profile = settings.profiles.iter().find(|one| one.id == layer);
    let defaults = settings.default_values.as_ref().unwrap();
    let values = profile.map_or(defaults, |one| &one.values).clone();
    let values = stored::followed(settings, values);
    let page = Workflow::from_json(values.workflow.as_ref().unwrap()).unwrap();
    let hold_ms = settings.hold_threshold_ms;
    let platform = settings::system_platform();
    let kept = make(&values, hold_ms, platform, settings.keyboard_implementation);
    assert!(kept.runs, "{layer}");
    (page, kept.made.workflow.exits)
}

/// What is [`in_use`], with the circles that wait for a release numbered in the
/// order the exits lead to them; every other keeps its number.
fn waiting_in_order((mut page, mut runs): (Workflow, Vec<Exit>)) -> (Workflow, Vec<Exit>) {
    let marked = page.extra[COMPLETE].as_array().unwrap().iter();
    let mut free: Vec<u32> = marked.map(|one| one.as_u64().unwrap() as u32).collect();
    free.sort_unstable();
    let mut left = free.clone().into_iter();
    let mut numbers = std::collections::BTreeMap::new();
    for exit in page.exits.iter().filter(|exit| free.contains(&exit.to)) {
        numbers
            .entry(exit.to)
            .or_insert_with(|| left.next().unwrap());
    }
    for exit in page.exits.iter_mut().chain(&mut runs) {
        for circle in [&mut exit.from, &mut exit.to] {
            *circle = numbers.get(circle).copied().unwrap_or(*circle);
        }
    }
    (page, runs)
}

/// Whether each layer's workflow is complete in the settings file.
fn complete_in_file(folder: &TempDir) -> [bool; 2] {
    let file = std::fs::read(folder.path().join("settings_store.json")).unwrap();
    let file: Value = serde_json::from_slice(&file).unwrap();
    let settings: AppSettings = serde_json::from_value(file["settings"].clone()).unwrap();
    LAYERS.map(|layer| {
        let workflow = stored::of_layer(&settings, layer).unwrap();
        workflow.get(COMPLETE).is_some()
    })
}

/// As on each system, whichever the test runs on: their factory's keys differ.
#[test]
fn what_the_rules_stored_the_coordinator_reads_and_stores_as_its_own() {
    use danywhere_core::append_text::KeyPlatform::{Linux, Macos, Windows};
    for platform in [Macos, Windows, Linux] {
        settings::on_system(platform, || {
            println!("on {platform:?}");
            stored_by_the_rules_and_read_by_the_coordinator();
        });
    }
}

fn stored_by_the_rules_and_read_by_the_coordinator() {
    // The same person, once with the rules deciding first, once never.
    let folders = [Rules, Coordinator].map(|who| {
        let folder = TempDir::new().unwrap();
        run(&folder, who, names_a_state);
        folder
    });
    assert_eq!(
        folders.each_ref().map(complete_in_file),
        [[true; 2], [false; 2]]
    );

    let read = |folder: &TempDir| {
        run(folder, Coordinator, |disk| {
            let settings = settings::load(disk);
            LAYERS.map(|layer| in_use(&settings, layer))
        })
    };
    let [back, never] = folders.each_ref().map(read);
    assert_eq!(back, never);
    assert!(back.iter().all(|(page, runs)| page.exits == *runs));
    assert_eq!(back[1].0.circle_names[&1], "Speaking at work");
    // Reading it changes nothing in the file.
    assert_eq!(complete_in_file(&folders[0]), [true; 2]);

    // A change there stores the layer it was made in as the coordinator does.
    let changed = |folder: &TempDir| {
        run(folder, Coordinator, |disk| {
            settings::load(disk);
            change(disk, WORK, &Edit::SetHoldMs { ms: 700 });
        });
        read(folder)
    };
    let [back, never] = folders.each_ref().map(changed);
    assert_eq!(back, never);
    assert_eq!(back[1].0.hold_ms, 700);
    assert_eq!(complete_in_file(&folders[0]), [true, false]);

    // And the rules, deciding again, have both complete. The circles that wait
    // for a release got their numbers from the factory's picture in the one,
    // and as the next free ones in the other: that alone may differ.
    let again = folders.each_ref().map(|folder| {
        run(folder, Rules, |disk| {
            let settings = settings::load(disk);
            LAYERS.map(|layer| waiting_in_order(in_use(&settings, layer)))
        })
    });
    assert_eq!(again[0], again[1]);
    for ((page, runs), (_, older)) in again[0].iter().zip(&back) {
        assert!(page.exits == *runs && runs.len() > older.len());
    }
}
