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

fn on_every_machine(mut look: impl FnMut(KeyPlatform, KeyboardImplementation, &str)) {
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

/// Lists with a hold shortcut: the factory's, one alone, one beside a start
/// shortcut and other ends, and the last with nothing but that end beside it.
fn with_a_hold(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> [(&'static str, AppSettings); 4] {
    let x = |starts: &[&str], ends: &[&str]| {
        with_lists(platform, library, |settings| {
            settings.start_keys = starts.iter().map(|keys| start("start", keys)).collect();
            settings.hold_keys = vec![end("x", "ctrl+x")];
            settings.end_keys = ends.iter().map(|keys| end(keys, keys)).collect();
        })
    };
    [
        (
            "the factory",
            settled(stored_on(platform, library), platform),
        ),
        ("a hold alone", x(&[], &[])),
        (
            "a hold beside a start",
            a_start_and_a_hold(platform, library),
        ),
        ("a hold beside an end", x(&["ctrl+space"], &["ctrl+space"])),
    ]
}

/// Whether `key`, held past its hold time and let go of at rest, drops a
/// recording that showed.
fn drops_what_showed(
    settings: &AppSettings,
    key: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    let mut keyboard = Keyboard::new(settings, platform, library);
    keyboard.press(key);
    keyboard.until(keyboard.now + HOLD_MS + 100);
    let shows = keyboard.phase() == (true, true);
    keyboard.release(key);
    shows && keyboard.did.iter().any(|did| did == "discard_recording")
}

/// Whichever box for letting go of a key or for its hold time a person takes
/// away of the factory's keys and of a hold shortcut's, alone and beside other
/// ends: that key held past its hold time and let go of drops no recording that
/// showed.
#[test]
fn whichever_box_is_gone_a_held_key_drops_no_recording_that_shows() {
    let (mut steps, mut wrong) = (0, Vec::new());
    on_every_machine(|platform, library, name| {
        for (case, whole) in with_a_hold(platform, library) {
            for exit in exits_of(&whole, platform) {
                let (On::Release | On::Time, Some(key)) = (&exit.on, &exit.keys) else {
                    continue;
                };
                steps += 1;
                let gone = [exit.id.clone()];
                let settings = without(&whole, &gone, platform).expect("the page takes it");
                if drops_what_showed(&settings, key, platform, library) {
                    wrong.push(format!(
                        "{name}, {case}, without {:?} {key} in {}",
                        exit.on, exit.from
                    ));
                }
            }
        }
    });
    none_wrong("held keys that drop a recording that showed", steps, &wrong);
}

/// `settings` with `steps` at the box `id`, as another program would leave the
/// file, read at the next start.
fn doing_instead(
    settings: &AppSettings,
    id: &str,
    steps: &[&str],
    platform: KeyPlatform,
) -> AppSettings {
    let mut settings = settings.clone();
    let values = settings.default_values.as_mut().unwrap();
    for stored in [values.workflow.as_mut(), settings.workflow.as_mut()] {
        let exits = stored.unwrap()["exits"].as_array_mut().unwrap();
        let mut exits = exits.iter_mut();
        let exit = exits.find(|exit| exit["id"] == *id).expect("the box");
        let steps = steps.iter().map(|step| serde_json::json!({ "do": step }));
        exit["steps"] = steps.collect();
    }
    stored::settle(&mut settings, platform, None);
    settings
}

/// The release that ends what a held key recorded is drawn and doesn't run,
/// whatever is wrong with it: no more than without it does the key drop a
/// recording that showed.
#[test]
fn a_release_that_doesnt_run_drops_no_recording_that_shows() {
    let broken: [(&str, &[&str]); 4] = [
        (
            "something unknown",
            &["stop_recording", "recognize", "dance"],
        ),
        ("what it needs is missing", &["stop_recording", "insert"]),
        (
            "the profile never post-processes",
            &[
                "stop_recording",
                "recognize",
                "post_process",
                "history",
                "insert",
            ],
        ),
        ("the recording runs on", &[]),
    ];
    let (mut steps, mut wrong) = (0, Vec::new());
    on_every_machine(|platform, library, name| {
        for (case, mut whole) in with_a_hold(platform, library) {
            // One box changed by the person: the workflow is theirs, not the lists'.
            let toggle = exits_of(&whole, platform)
                .into_iter()
                .find(|exit| exit.on == On::Command)
                .expect("a command");
            whole.post_process_mode = crate::settings::PostProcessMode::Never;
            whole = settled(whole, platform);
            whole = without(&whole, &[toggle.id], platform).expect("the page takes it");
            for exit in exits_of(&whole, platform) {
                let ends = exit.steps.iter();
                let ends = ends
                    .clone()
                    .any(|step| step.action == Action::StopRecording);
                let (On::Release, Some(key), true) = (&exit.on, &exit.keys, ends) else {
                    continue;
                };
                for (why, does) in broken {
                    steps += 1;
                    let settings = doing_instead(&whole, &exit.id, does, platform);
                    if drops_what_showed(&settings, key, platform, library) {
                        wrong.push(format!("{name}, {case}, {key} in {}: {why}", exit.from));
                    }
                }
            }
        }
    });
    assert!(steps > 0);
    none_wrong("held keys whose release doesn't run", steps, &wrong);
}

/// ⌃X records secretly, and only ⌃Space ends that with its text: drawn where a
/// press can begin secretly, it goes on there. Read where none can, by another
/// system or library, what ⌃X records shows at once, so its press begins nothing.
#[test]
fn a_secret_start_begins_nothing_it_drops_where_it_would_show() {
    let (mac, own) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let whole = a_start_and_a_hold(mac, own);
    let exits = exits_of(&whole, mac);
    let secret = |step: &crate::workflow::Step| step.action == Action::StartSecret;
    let start = exits.iter().find(|exit| exit.steps.iter().any(secret));
    let from = start.expect("a secret start").to;
    let of_it = exits.iter().filter(|exit| exit.from == from);
    let gone = of_it.filter(|exit| {
        exit.on == On::Time || exit.on == On::Press && exit.keys.as_deref() == Some("ctrl+space")
    });
    let mut edits: Vec<Edit> = gone
        .map(|exit| Edit::RemoveExit {
            exit: exit.id.clone(),
        })
        .collect();
    assert_eq!(edits.len(), 2);
    let ends = [
        "reveal_recording",
        "stop_recording",
        "recognize",
        "history",
        "insert",
    ];
    let (new, rest) = (
        |nr: u32| serde_json::json!({ "new": nr }),
        serde_json::json!({ "circle": REST }),
    );
    for (from, on, keys, to, does) in [
        (
            serde_json::json!({ "circle": from }),
            "press",
            "ctrl+space",
            new(0),
            &ends[..],
        ),
        (new(0), "release", "ctrl+x", new(1), &[]),
        (new(0), "release", "ctrl+space", new(2), &[]),
        (new(1), "release", "ctrl+space", rest.clone(), &[]),
        (new(2), "release", "ctrl+x", rest.clone(), &[]),
    ] {
        let steps: Vec<_> = does
            .iter()
            .map(|step| serde_json::json!({ "do": step }))
            .collect();
        let edit = serde_json::json!({ "op": "add_exit", "from": from, "on": on, "keys": keys,
            "to": to, "steps": steps, "like": null });
        edits.push(serde_json::from_value(edit).expect("an edit"));
    }
    let mut drawn = whole.clone();
    let edit = Edit::Several { edits };
    stored::edit_layer(&mut drawn, DEFAULT_PROFILE_ID, &edit, mac).expect("the page takes it");
    on_every_machine(|platform, library, name| {
        let mut settings = drawn.clone();
        settings.keyboard_implementation = library;
        stored::settle(&mut settings, platform, None);
        let dropped = drops_what_showed(&settings, "ctrl+x", platform, library);
        assert!(!dropped, "{name}");
        let is_heard = |library| {
            let keyboard = Keyboard::new(&settings, platform, library);
            keyboard.hears("ctrl+x").is_some()
        };
        assert_eq!(
            is_heard(library),
            (platform, library) == (mac, own),
            "{name}"
        );
        // Tauri's stands in for the library in use while a password field has the
        // keys (macOS Secure Input), and holds none back.
        assert!(!is_heard(KeyboardImplementation::Tauri), "{name}");
    });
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
