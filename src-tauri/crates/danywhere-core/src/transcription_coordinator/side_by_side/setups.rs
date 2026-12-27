//! The computers the sequences are played on: a system, a keyboard library
//! and the settings, each with a few profiles beside the defaults.

use std::sync::Arc;

use super::super::workflow_proof::{library_name, system_name};
use super::super::workflow_states::{
    doing, edited, ending, exit, factory, known, spoken_end, App, REST_, THREE, TWO,
};
use super::{Setup, HOLD_MS};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::{stored, Action, On};

/// The same keys to start with, and one other key to end ([`other_end`]).
pub(super) const OTHER_END: &str = "profile_other_end";
/// One key starts and ends, or holds ([`other_key`]); none of the defaults'
/// means anything.
pub(super) const OTHER_KEYS: &str = "profile_other_keys";
/// The defaults' keys, and none for an instruction.
pub(super) const NO_INSTRUCTION: &str = "profile_no_instruction";
/// Each with the name a sequence calls it by.
pub(super) const PROFILES: [(&str, &str); 3] = [
    ("other end", OTHER_END),
    ("other keys", OTHER_KEYS),
    ("no instruction", NO_INSTRUCTION),
];

/// The key that ends in [`OTHER_END`]: on Linux, where only what starts is
/// registered during a recording, the factory's second one that starts.
pub(super) fn other_end(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Linux => "ctrl+alt+shift+space",
        _ => "f6",
    }
}

/// The key of [`OTHER_KEYS`]: F5, on Linux with the modifiers without which
/// it isn't registered there.
pub(super) fn other_key(platform: KeyPlatform) -> &'static str {
    match platform {
        KeyPlatform::Linux => "ctrl+alt+f5",
        _ => "f5",
    }
}

fn key(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        append_text: " ".to_string(),
        ..EndKey::default()
    }
}

/// `settings` with [`PROFILES`], as the app reads them.
fn with_profiles(mut settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let change = |id: &str, values: &mut ProfileValues| match id {
        OTHER_END => {
            values.end_keys = vec![key("other_end", other_end(platform))];
            // On Linux it is the instruction's otherwise.
            if platform == KeyPlatform::Linux {
                values.instruction_keys.clear();
            }
        }
        OTHER_KEYS => {
            values.start_keys.truncate(1);
            values.start_keys[0].shortcut = other_key(platform).to_string();
            values.hold_keys = vec![key("hold_other", other_key(platform))];
            values.end_keys = vec![key("press_other", other_key(platform))];
            values.instruction_keys.clear();
        }
        _ => values.instruction_keys.clear(),
    };
    settings.profiles.clear();
    for (name, id) in PROFILES {
        let profile =
            crate::profiles::profile_for_test(&settings, id, name, |values| change(id, values));
        settings.profiles.push(profile);
    }
    stored::settle(&mut settings, platform, None);
    settings
}

pub(super) fn setup(
    name: impl Into<String>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    settings: AppSettings,
) -> Arc<Setup> {
    let app = App::new(&settings, platform, library);
    Arc::new(Setup {
        name: format!(
            "{} on {} with {}",
            name.into(),
            system_name(platform),
            library_name(library)
        ),
        platform,
        library,
        settings,
        app,
        outcomes: Default::default(),
    })
}

/// The factory's keys, and [`PROFILES`].
pub(super) fn as_new(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let settings = with_profiles(factory(platform, library), platform);
    setup("factory", platform, library, settings)
}

/// The keys of `values` alone.
pub(super) fn of_lists(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    values: &ProfileValues,
) -> Arc<Setup> {
    let mut settings = factory(platform, library);
    settings.profiles.clear();
    let mut values = values.clone();
    values.workflow = None;
    settings.default_values = Some(values);
    crate::profile_layers::propagate(&mut settings);
    settings.hold_threshold_ms = HOLD_MS;
    stored::settle(&mut settings, platform, None);
    setup(name, platform, library, settings)
}

/// The factory's workflow with `edits` made on its page.
fn changed(
    name: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    edits: Vec<Edit>,
) -> Arc<Setup> {
    let settings = edited(
        &factory(platform, library),
        DEFAULT_PROFILE_ID,
        edits,
        platform,
    );
    setup(name, platform, library, with_profiles(settings, platform))
}

fn named(circle: Target, name: &str) -> Edit {
    Edit::SetCircleName {
        circle,
        name: Some(name.to_string()),
    }
}

/// ⌥Space switches into a state and back, and records nothing.
pub(super) fn option_space(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let edits = vec![
        exit(REST_, On::Press, "alt+space", TWO),
        exit(TWO, On::Press, "alt+space", REST_),
        named(TWO, "Dictate with Space"),
    ];
    changed("option-space-and-back", platform, library, edits)
}

/// ⌃F9 switches into a state and back; there T starts and ends.
pub(super) fn f9_and_t(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let end = known(&factory(platform, library), platform).end;
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(TWO, On::Press, "ctrl+f9", REST_),
        doing(exit(TWO, On::Press, "t", THREE), &[Action::StartRecording]),
        ending(THREE, "t", TWO, &end),
        named(TWO, "Dictate with T"),
    ];
    changed("f9-and-t", platform, library, edits)
}

/// ⌃F9 switches into a state only while it is down.
pub(super) fn while_down(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let free = known(&factory(platform, library), platform).free;
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(TWO, On::Release, "ctrl+f9", REST_),
        doing(
            exit(TWO, On::Press, "ctrl+f8", Target::Circle(free)),
            &[Action::StartRecording],
        ),
        named(TWO, "While F9 is down"),
    ];
    changed("while-down", platform, library, edits)
}

/// ⌃F9 or ⌃F7 leads into a state, which ⌃F9 leaves once it goes up.
pub(super) fn two_ways_in(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f9", TWO),
        exit(REST_, On::Press, "ctrl+f7", TWO),
        exit(TWO, On::Release, "ctrl+f9", REST_),
        exit(TWO, On::Press, "ctrl+f7", REST_),
        named(TWO, "Entered by two keys"),
    ];
    changed("two-ways-in", platform, library, edits)
}

/// ⌃F8 starts a recording once it goes up, which the start key ends.
pub(super) fn starts_at_release(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let known = known(&factory(platform, library), platform);
    let edits = vec![
        exit(REST_, On::Press, "ctrl+f8", TWO),
        doing(
            exit(TWO, On::Release, "ctrl+f8", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, &known.key, REST_, &known.end),
    ];
    changed("starts-at-release", platform, library, edits)
}

/// F8 ends a spoken instruction, and does nothing in a text.
pub(super) fn f8_in_the_instruction(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Arc<Setup> {
    let settings = factory(platform, library);
    let end = spoken_end(&settings, platform).expect("an end of an instruction");
    let edits = vec![ending(Target::Circle(end.from), "f8", REST_, &end)];
    changed("f8-in-the-instruction", platform, library, edits)
}

/// A workflow of the page's whose box at T has a step of a newer version.
pub(super) fn with_an_error(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let mut settings = f9_and_t(platform, library).settings.clone();
    for values in settings.default_values.iter_mut() {
        let workflow = values.workflow.as_mut().expect("a workflow of its own");
        let exits = workflow["exits"].as_array_mut().unwrap();
        let of_t = exits.iter_mut().find(|exit| exit["keys"] == "t").unwrap();
        of_t["steps"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "do": "from_a_newer_version" }));
    }
    crate::profile_layers::propagate(&mut settings);
    stored::settle(&mut settings, platform, None);
    setup("with-an-error", platform, library, settings)
}

/// ⌃X holds, ⌃Space starts and ends, F8 ends: on macOS with handy-keys ⌃X
/// records secretly until its hold time passed.
pub(super) fn secret(platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    let mut settings = factory(platform, library);
    let mut values = settings.default_values.clone().unwrap();
    values.workflow = None;
    values.start_keys.truncate(1);
    values.start_keys[0].shortcut = "ctrl+space".to_string();
    values.hold_keys = vec![key("hold_x", "ctrl+x")];
    values.end_keys = vec![key("press", "ctrl+space"), key("f8", "f8")];
    values.instruction_keys.clear();
    settings.default_values = Some(values);
    settings.profiles.clear();
    crate::profile_layers::propagate(&mut settings);
    stored::settle(&mut settings, platform, None);
    setup(
        "secret",
        platform,
        library,
        with_profiles(settings, platform),
    )
}
