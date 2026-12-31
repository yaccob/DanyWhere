//! The proof of `workflow_proof_tests.rs` with settings the workflow moved
//! into (the plan of the workflows, 2b and 2c): every settings file of
//! `danywhere-storage/settings-files/`, opened as the app opens it on each
//! system with each keyboard library, runs its stored workflow
//! (`workflow::stored::runs`), and each of its layers comes, over the
//! recorded sequences of keys, to what today's coordinator does with its
//! lists, exactly as the workflow the lists make: the same length, the
//! same sequences, the same SHA-256 of today's lines as
//! `workflow/tests/today_sequences.txt` holds for the case, and no
//! difference beside the known ones. Where the file's "Forward Typed Keys"
//! was off, no end of the stored one appends what was typed meanwhile.
//!
//! One key does something else, in that file under Linux: its start shortcut
//! begins nothing. No key ends such a recording there, since the end shortcut is
//! on a key Linux never hears, and a box that leads to no end that runs doesn't
//! run (`workflow::edit::named`). In every sequence that is as if nobody pressed
//! that key; whatever the others do they do as the lists have it.

use std::path::Path;

use super::today::HOLD_MS;
use super::workflow_proof::{
    facts, file_path, known_name, library_name, lines_without, prove_with, system_name, Case,
    Proved, ALWAYS, LIBRARIES, SYSTEMS,
};
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::workflow::stored::{runs, what_runs, Source};
use crate::workflow::tests::switched_off;
use crate::workflow::{same_but_for_numbers, REST};

/// What `today_sequences.txt` holds for the case `name`: its head line and
/// its known differences.
fn recorded(file: &str, name: &str) -> Vec<String> {
    let head = format!("## {name}\n");
    let start = file
        .find(&head)
        .unwrap_or_else(|| panic!("no case {name} in the file"))
        + head.len();
    file[start..]
        .lines()
        .take_while(|line| line.starts_with("length ") || line.starts_with("known difference "))
        .map(str::to_string)
        .collect()
}

/// `proved` as the file writes it.
fn as_recorded(proved: &Proved) -> Vec<String> {
    let mut lines = vec![format!(
        "length {}, {} sequences, sha256 {}",
        proved.length, proved.sequences, proved.sum
    )];
    for (mask, count) in &proved.known {
        lines.push(format!(
            "known difference {}: {count} sequences",
            known_name(*mask)
        ));
    }
    lines
}

#[test]
fn every_moved_settings_file_runs_its_stored_workflow_as_its_lists_on_every_system_and_library() {
    let recorded_file = std::fs::read_to_string(file_path("today_sequences.txt")).unwrap();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut versions: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .filter(|name| folder.join(name).join("settings_store.json").is_file())
        .collect();
    versions.sort();
    assert!(versions.len() >= 9, "only {versions:?}");
    let mut cases = 0;
    for version in versions {
        let text =
            std::fs::read_to_string(folder.join(&version).join("settings_store.json")).unwrap();
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        let off = file["settings"]["forward_typed_keys"] == false;
        for platform in SYSTEMS {
            for library in LIBRARIES {
                let mut stored = file["settings"].clone();
                stored["keyboard_implementation"] = serde_json::to_value(library).unwrap();
                stored["hold_threshold_ms"] = HOLD_MS.into();
                let settings = crate::settings::loaded_for(&facts(platform), stored);
                let defaults = settings.default_values.clone().unwrap();
                let layers = std::iter::once((format!("file {version} defaults"), defaults)).chain(
                    settings.profiles.iter().map(|profile| {
                        // A profile that follows the defaults' workflow
                        // holds no copy; the defaults' applies.
                        let mut values = profile.values.clone();
                        values.workflow =
                            crate::workflow::stored::of_layer(&settings, &profile.id).cloned();
                        (format!("file {version} profile {}", profile.id), values)
                    }),
                );
                for (layer, values) in layers {
                    let name = format!(
                        "{layer} on {} with {}",
                        system_name(platform),
                        library_name(library)
                    );
                    let (made, source) = runs(&values, HOLD_MS, platform, library);
                    assert_eq!(source, Source::Stored, "{name}");
                    let lists = crate::workflow::from_lists(&values, HOLD_MS, platform, library);
                    let mut whole = crate::workflow::complete::whole(&lists.workflow);
                    if off {
                        whole = switched_off(&whole, &lists);
                    }
                    // Under the numbers its circles have in the file.
                    let same = same_but_for_numbers(&made.workflow, &whole);
                    assert!(same, "{name}: {:?} isn't {whole:?}", made.workflow);
                    assert_eq!(made.origins, lists.origins, "{name}");
                    // At rest every key does what is drawn for it but the
                    // start no key ends.
                    let drawn = made.workflow.clone();
                    let (running, _) = what_runs(made);
                    let mut silent = drawn.exits_from(REST).filter(|exit| {
                        let mut runs = running.workflow.exits.iter();
                        !runs.any(|one| one.id == exit.id)
                    });
                    let silent_key = silent.next().and_then(|exit| exit.keys.clone());
                    assert_eq!(silent.count(), 0, "{name}");
                    let start = values.start_keys[0].shortcut.clone();
                    let no_key_ends_it = off && platform == KeyPlatform::Linux;
                    assert_eq!(silent_key, no_key_ends_it.then_some(start), "{name}");
                    let case_of = |values| Case {
                        name: name.clone(),
                        platform,
                        library,
                        values,
                        whole: false,
                        main: false,
                    };
                    let of_the_lists = case_of(ProfileValues {
                        workflow: None,
                        ..values.clone()
                    });
                    let case = case_of(values);
                    let proved = prove_with(&case, ALWAYS[1], vec![running]);
                    assert_eq!(proved.differing, 0, "{name}: {:?}", proved.differ);
                    assert_eq!(
                        proved.follow_differing, 0,
                        "{name}: {:?}",
                        proved.follow_differ
                    );
                    match silent_key.as_deref() {
                        None => assert_eq!(
                            as_recorded(&proved),
                            recorded(&recorded_file, &name),
                            "{name}"
                        ),
                        unheard => assert_eq!(
                            lines_without(&case, ALWAYS[1], None),
                            lines_without(&of_the_lists, ALWAYS[1], unheard),
                            "{name}"
                        ),
                    }
                    cases += 1;
                }
            }
        }
    }
    eprintln!("{cases} moved layers proved");
}
