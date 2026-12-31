//! A hold shortcut whose box for letting go of it a person took away on the
//! page "Workflow": no recording begins that no way brings the text of
//! (`workflow::runnable`), and one its key drops is told of. On every system with
//! every keyboard library, whatever system the tests run on.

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

/// Whether the page says of `key` that letting go of it drops the recording.
fn says_it_drops(
    settings: &AppSettings,
    key: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    let hints = Shown::of(settings, platform, library).view.hints;
    let mut hints = hints.iter().filter(|hint| hint.code == "release-drops");
    hints.any(|hint| hint.keys.as_deref() == Some(key))
}

/// Whichever box for letting go of a key or for its hold time a person takes
/// away of the factory's keys and of a hold shortcut's: that key held past its
/// hold time and let go of drops a recording that showed only beside another
/// end, and the page says so.
#[test]
fn whichever_box_is_gone_a_held_key_that_drops_what_shows_is_told_of() {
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
                let drops = drops_what_showed(&settings, key, platform, library);
                let is_told =
                    case != "a hold alone" && says_it_drops(&settings, key, platform, library);
                if drops && !is_told {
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
/// whatever is wrong with it: the key does what it does without that box, and
/// where that drops a recording that showed, the page says so.
#[test]
fn a_release_that_doesnt_run_is_to_a_held_key_as_one_taken_away() {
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
                let gone = without(&whole, std::slice::from_ref(&exit.id), platform);
                let gone = gone.expect("the page takes it");
                let drops = drops_what_showed(&gone, key, platform, library);
                for (why, does) in broken {
                    steps += 1;
                    let settings = doing_instead(&whole, &exit.id, does, platform);
                    let is_told = says_it_drops(&settings, key, platform, library);
                    if drops_what_showed(&settings, key, platform, library) != drops
                        || drops && !is_told
                    {
                        wrong.push(format!("{name}, {case}, {key} in {}: {why}", exit.from));
                    }
                }
            }
        }
    });
    assert!(steps > 0);
    none_wrong("held keys whose release doesn't run", steps, &wrong);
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
