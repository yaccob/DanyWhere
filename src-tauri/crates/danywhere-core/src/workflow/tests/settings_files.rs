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
