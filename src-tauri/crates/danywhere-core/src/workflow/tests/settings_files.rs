//! Every settings file of `danywhere-storage/settings-files/`, one per
//! settings model since 0.8.0, opened as the app opens it, makes a
//! workflow for the defaults and each profile that runs (no check finds an
//! error), on every system with every keyboard library, and leaves nothing
//! of the lists out: a store the app runs with today never ends without a
//! workflow.

use std::path::Path;

use super::super::*;
use super::every_context;
use crate::append_text::KeyPlatform;
use crate::settings::SystemFacts;

#[test]
fn every_kept_settings_file_makes_workflows_that_pass_every_check() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut files = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path().join("settings_store.json");
        if !path.is_file() {
            continue;
        }
        files += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
            let facts = SystemFacts {
                platform: Some(platform),
                ..SystemFacts::default()
            };
            let mut settings = crate::settings::loaded_for(&facts, stored["settings"].clone());
            for context in every_context()
                .into_iter()
                .filter(|context| context.platform == platform)
            {
                settings.keyboard_implementation = context.library;
                let workflows = for_settings(&settings, platform);
                let layers = std::iter::once(("defaults".to_string(), workflows.defaults))
                    .chain(workflows.profiles);
                for (layer, made) in layers {
                    assert_eq!(
                        made.left_out,
                        vec![],
                        "{}, {layer}, {context:?}",
                        path.display()
                    );
                    let problems = check(&made.workflow, &context);
                    assert_eq!(
                        errors(&problems),
                        Vec::<&Problem>::new(),
                        "{}, {layer}, {context:?}",
                        path.display()
                    );
                }
            }
        }
    }
    assert!(
        files >= 9,
        "only {files} settings files in {}",
        folder.display()
    );
}

/// The facts of the three Linux sessions the old files' tests open them in
/// (`danywhere-storage`'s `settings_disk/old_files.rs`), and of macOS and
/// Windows.
fn sessions() -> Vec<SystemFacts> {
    let linux = |layer_shell: bool, reads: bool| SystemFacts {
        platform: Some(KeyPlatform::Linux),
        overlay_layer_shell: layer_shell,
        selection_on_request: Some(reads),
        ..SystemFacts::default()
    };
    let other = |platform| SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    vec![
        linux(false, true),
        linux(true, true),
        linux(false, false),
        other(KeyPlatform::Macos),
        other(KeyPlatform::Windows),
    ]
}

#[test]
fn every_kept_settings_file_runs_its_steps_with_its_profiles_values_as_before() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut files = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path().join("settings_store.json");
        if !path.is_file() {
            continue;
        }
        files += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        for facts in sessions() {
            let platform = facts.platform.unwrap();
            let settings = crate::settings::loaded_for(&facts, stored["settings"].clone());
            let workflows = for_settings(&settings, platform);
            let mut layers = vec![(
                "defaults".to_string(),
                crate::profiles::default_values(&settings),
                workflows.defaults,
            )];
            for (id, made) in workflows.profiles {
                let values = crate::profiles::values_of(&settings, &id).unwrap();
                layers.push((id, values, made));
            }
            for (layer, values, made) in layers {
                let case = |what: &str| format!("{}, {layer}, {facts:?}, {what}", path.display());
                // Every exit runs with the layer's values: no step has
                // one of its own.
                for exit in &made.workflow.exits {
                    let taken = ExitValues::of(
                        &exit.steps,
                        exit.pieces.as_ref(),
                        &made.workflow.defaults,
                        &values,
                    );
                    assert!(!taken.own, "{}", case(&exit.id));
                    assert_eq!(taken.values, values, "{}", case(&exit.id));
                    // The pieces as before rules came: the text goes along
                    // and is disabled, the context stays as it is.
                    assert_eq!(
                        taken.pieces.text,
                        crate::workflow::Pieces::factory().text,
                        "{}",
                        case(&exit.id)
                    );
                    assert_eq!(
                        taken.pieces.context.after,
                        crate::workflow::After::Kept,
                        "{}",
                        case(&exit.id)
                    );
                }
                // Each end reads what its fields said.
                let ends = values
                    .end_keys
                    .iter()
                    .chain(&values.hold_keys)
                    .chain(&values.instruction_keys);
                for end in ends {
                    let taken = crate::end_steps::ExitSteps::of_end(end, values.post_process_mode)
                        .values_in(&values, &crate::workflow::Defaults::factory());
                    assert_eq!(
                        taken.earlier_dictations,
                        end.send_context,
                        "{}",
                        case(&end.id)
                    );
                    assert_eq!(
                        taken.collected_context,
                        end.send_collected_context,
                        "{}",
                        case(&end.id)
                    );
                    assert_eq!(
                        taken.pieces,
                        crate::workflow::Pieces {
                            context: crate::workflow::PieceRule {
                                along: end.send_collected_context,
                                after: crate::workflow::After::Kept,
                            },
                            ..crate::workflow::Pieces::factory()
                        },
                        "{}",
                        case(&end.id)
                    );
                    assert_eq!(
                        taken.prompt_id.unwrap_or_default(),
                        crate::end_steps::recorded_prompt_id(end),
                        "{}",
                        case(&end.id)
                    );
                }
            }
        }
    }
    assert!(files >= 9, "only {files} settings files");
}
