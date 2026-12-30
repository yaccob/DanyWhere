//! A hold shortcut whose box for letting go of it a person took away on the
//! page "Workflow": no recording begins that could only be dropped
//! (`workflow::runnable`). On every system with every keyboard library,
//! whatever system the tests run on.

use super::*;
use crate::workflow::{Action, Exit};

/// The lists `make` puts into the settings, as stored.
fn with_lists(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    make: impl FnOnce(&mut AppSettings),
) -> AppSettings {
    let mut settings = stored_on(platform, library);
    settings.instruction_keys = Vec::new();
    make(&mut settings);
    settled(settings, platform)
}

/// ⌃Space starts and ends, ⌃X holds, ↩ ends.
fn a_start_and_a_hold(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    with_lists(platform, library, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        settings.hold_keys = vec![end("x", "ctrl+x")];
        settings.end_keys = vec![end("press", "ctrl+space"), end("enter", "return")];
    })
}

fn exits_of(settings: &AppSettings, platform: KeyPlatform) -> Vec<Exit> {
    workflow_for(
        rules_decide(),
        settings,
        platform,
        settings.keyboard_implementation,
    )
    .made
    .workflow
    .exits
    .clone()
}

/// The box a release of `keys` takes where it does `action`.
fn release_that(exits: &[Exit], keys: &str, action: Action) -> String {
    let found = exits.iter().find(|exit| {
        exit.on == On::Release
            && exit.keys.as_deref() == Some(keys)
            && exit.steps.iter().any(|step| step.action == action)
    });
    found.expect("the box").id.clone()
}

/// `settings` with the boxes `gone` taken away on the page in one change, or
/// why it refuses.
fn without(
    settings: &AppSettings,
    gone: &[String],
    platform: KeyPlatform,
) -> Result<AppSettings, String> {
    let mut settings = settings.clone();
    let edits = gone
        .iter()
        .map(|exit| Edit::RemoveExit { exit: exit.clone() })
        .collect();
    let edit = Edit::Several { edits };
    stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
        .map_err(|refused| refused.code)?;
    stored::settle(&mut settings, platform, None);
    Ok(settings)
}

fn on_every_machine(look: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            look(platform, library, &name);
        }
    }
}

fn press_end() -> String {
    format!(
        "stop_recording as {:?}",
        EndChoice::Key("press".to_string())
    )
}

/// Whichever box for letting go of a key or for its hold time a person takes
/// away of the factory's keys and beside a hold shortcut alone: that key held
/// past its hold time and let go of drops no recording that showed.
#[test]
fn whichever_box_is_gone_a_held_key_drops_no_recording_that_shows() {
    let (mut steps, mut wrong) = (0, Vec::new());
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let factory = settled(stored_on(platform, library), platform);
            let alone = with_lists(platform, library, |settings| {
                settings.start_keys = Vec::new();
                settings.hold_keys = vec![end("x", "ctrl+x")];
                settings.end_keys = Vec::new();
            });
            for (case, whole) in [("the factory", factory), ("a hold alone", alone)] {
                for exit in exits_of(&whole, platform) {
                    let (On::Release | On::Time, Some(key)) = (&exit.on, &exit.keys) else {
                        continue;
                    };
                    steps += 1;
                    let mut settings = whole.clone();
                    let edit = Edit::RemoveExit {
                        exit: exit.id.clone(),
                    };
                    stored::change_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
                        .expect("the page takes it");
                    stored::settle(&mut settings, platform, None);
                    let mut keyboard = Keyboard::new(&settings, platform, library);
                    keyboard.press(key);
                    keyboard.until(keyboard.now + HOLD_MS + 100);
                    let shows = keyboard.phase() == (true, true);
                    keyboard.release(key);
                    if shows && keyboard.did.iter().any(|did| did == "discard_recording") {
                        wrong.push(format!(
                            "{platform:?} {library:?}, {case}, without {:?} {key} in {}",
                            exit.on, exit.from
                        ));
                    }
                }
            }
        }
    }
    none_wrong("held keys that drop a recording that showed", steps, &wrong);
}

/// No microphone stays open unseen: a key let go of before its hold time drops
/// what it recorded in secret, whichever of its boxes in the recording is gone.
#[test]
fn a_short_tap_leaves_no_secret_recording_whatever_box_of_it_is_gone() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let whole = a_start_and_a_hold(platform, library);
    let boxes: Vec<String> = exits_of(&whole, platform)
        .iter()
        .filter(|exit| matches!(exit.on, On::Time | On::Release))
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+x"))
        .map(|exit| exit.id.clone())
        .collect();
    assert!(boxes.len() > 1, "{boxes:?}");
    let mut taken = 0;
    for picked in 1..1usize << boxes.len() {
        let gone: Vec<String> = (0..boxes.len())
            .filter(|at| picked >> at & 1 == 1)
            .map(|at| boxes[at].clone())
            .collect();
        let Ok(settings) = without(&whole, &gone, platform) else {
            continue;
        };
        let mut keyboard = Keyboard::new(&settings, platform, library);
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + 40);
        keyboard.release("ctrl+x");
        keyboard.until(keyboard.now + 3 * HOLD_MS);
        assert_eq!(
            keyboard.phase(),
            (false, false),
            "{gone:?}: {:?}",
            keyboard.did
        );
        taken += 1;
    }
    assert!(taken > 0);
}

// ---- The second description --------------------------------------------------

#[path = "workflow_release_gone_offers_tests.rs"]
mod offers;

#[path = "workflow_release_gone_cases_tests.rs"]
mod cases;
