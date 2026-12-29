//! The templates' workflows as the drawer's checks of its lines draw them
//! (`src/lib/workflowDiagram/straighten.test.ts`).

use std::path::Path;

use super::super::templates::Template;
use super::super::{stored, view::view};
use super::view::settings_on;
use crate::append_text::KeyPlatform;
use crate::profile_layers::Scope;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::on_system;
use crate::workflow::complete::testing::as_in_the_files;

/// Each template taken over on each system, whichever one the test runs on, so
/// that a change says on any of them which pictures it alters on the others.
/// `DANYWHERE_WRITE_WORKFLOW_VIEWS=1` writes them anew.
#[test]
fn the_templates_the_drawer_is_checked_with_are_the_programs() {
    as_in_the_files(templates);
}

fn templates() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/lib/workflowDiagram/testdata/templates.json");
    let mut kept: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let writing = std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some();
    let mut stale = Vec::new();
    for (platform, name) in [
        (KeyPlatform::Macos, "macos"),
        (KeyPlatform::Windows, "windows"),
        (KeyPlatform::Linux, "linux"),
    ] {
        for template in Template::ALL {
            let shown = on_system(platform, || shown(template, platform));
            let template = serde_json::to_value(template).unwrap();
            let key = format!("template-{}-{name}", template.as_str().unwrap());
            if writing {
                kept.insert(key, shown);
            } else if kept.get(&key) != Some(&shown) {
                stale.push(key);
            }
        }
    }
    if writing {
        let written = serde_json::to_string(&kept).unwrap() + "\n";
        std::fs::write(&path, written).unwrap();
    }
    assert!(
        stale.is_empty(),
        "{} in {} is not what the program shows; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        stale.join(", "),
        path.display()
    );
}

/// What the page shows of the defaults on `platform` with `template` taken over.
fn shown(template: Template, platform: KeyPlatform) -> serde_json::Value {
    let mut settings = settings_on(platform);
    stored::apply_template(&mut settings, DEFAULT_PROFILE_ID, template, platform).unwrap();
    stored::settle(&mut settings, platform, None);
    let shown = view(&settings, &Scope::Defaults, platform, false).unwrap();
    assert!(!shown.follows_defaults);
    serde_json::to_value(shown).unwrap()
}
