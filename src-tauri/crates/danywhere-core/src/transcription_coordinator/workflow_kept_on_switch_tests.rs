//! A hold shortcut held past its hold time while another profile's keys take
//! over, and let go of there. Where that profile's workflow has the box for
//! letting go of it, the dictation ends with its text; where a person took
//! that box away on the page "Workflow", the recording runs on until an end
//! key ends it. Dropped it never is. On every system with every keyboard
//! library, whatever system the tests run on.

use super::*;
use crate::profiles::Profile;
use crate::workflow::{Action, Exit};

const WORK: &str = "work";

/// The box for letting go of ⌃X held past its hold time.
fn lets_go_of_x(exit: &Exit) -> bool {
    exit.on == On::Release
        && exit.keys.as_deref() == Some("ctrl+x")
        && exit
            .steps
            .iter()
            .any(|step| step.action == Action::StopRecording)
}

/// A box ↩ ends a recording with.
fn ends_with_enter(exit: &Exit) -> bool {
    exit.on == On::Press && exit.keys.as_deref() == Some("return")
}

/// ⌃X holds, ⌃Space starts and ends, ↩ ends: the keyboard while the keys of
/// the defaults apply, and while those of the profile [`WORK`] do, which has
/// the same shortcuts and lacks the first box that is `gone`.
fn defaults_and_work(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    gone: fn(&Exit) -> bool,
) -> [Keyboard; 2] {
    let mut settings = stored_on(platform, library);
    settings.start_keys = vec![start("start", "ctrl+space")];
    settings.hold_keys = vec![end("x", "ctrl+x")];
    settings.end_keys = vec![end("press", "ctrl+space"), end("enter", "return")];
    settings.instruction_keys = Vec::new();
    let mut settings = settled(settings, platform);
    let values = ProfileValues::from_settings(&settings);
    settings.profiles.push(Profile::new(WORK, "Work", values));
    stored::settle(&mut settings, platform, None);
    let defaults = Keyboard::new(&settings, platform, library);
    let exits = &defaults.kept.made.workflow.exits;
    let exit = exits.iter().find(|exit| gone(exit)).expect("the box");
    let edit = Edit::RemoveExit {
        exit: exit.id.clone(),
    };
    stored::edit_layer(&mut settings, WORK, &edit, platform).expect("the page takes it");
    stored::settle(&mut settings, platform, None);
    let profile = settings.profiles.iter().find(|profile| profile.id == WORK);
    let values = profile.expect("the profile").values.clone();
    let mut applied = settings.clone();
    stored::followed(&settings, values).apply_to(&mut applied);
    let mut work = Keyboard::new(&applied, platform, library);
    work.layer = WORK;
    assert_ne!(
        work.kept.made.workflow, defaults.kept.made.workflow,
        "the profile's workflow is its own"
    );
    [defaults, work]
}

/// ⌃X goes down while the keys of `from` apply and is held past its hold
/// time; those of `to` take over, and it is let go of.
fn held_through(from: &Keyboard, to: &Keyboard) -> Keyboard {
    let mut keyboard = from.clone();
    keyboard.press("ctrl+x");
    keyboard.until(keyboard.now + HOLD_MS + 100);
    assert_eq!(keyboard.phase(), (true, true), "held, it records");
    keyboard.settings = to.settings.clone();
    keyboard.kept = to.kept.clone();
    keyboard.at_rest = to.at_rest.clone();
    keyboard.recording = to.recording.clone();
    keyboard.states = to.states.clone();
    keyboard.layer = to.layer;
    keyboard.release("ctrl+x");
    keyboard
}

/// How often a recording ended with its text, and how often it was dropped.
fn ended_and_dropped(keyboard: &Keyboard) -> (usize, usize) {
    let count = |what: &str| {
        let did = keyboard.did.iter();
        did.filter(|did| did.starts_with(what)).count()
    };
    (count("stop_recording"), count("discard_recording"))
}

/// ⌃Space starts the next dictation and ends it with its text.
fn the_next_one_works(keyboard: &mut Keyboard) -> bool {
    keyboard.did.clear();
    keyboard.press("ctrl+space");
    keyboard.release("ctrl+space");
    let started = keyboard.phase() == (true, true);
    keyboard.press("ctrl+space");
    keyboard.release("ctrl+space");
    started && keyboard.phase() == (false, false) && ended_and_dropped(keyboard) == (1, 0)
}

/// Every system with every keyboard library on which `look` finds what it
/// names wrong.
fn wrong_on(look: impl Fn(KeyPlatform, KeyboardImplementation) -> Vec<String>) -> Vec<String> {
    let mut wrong = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            let here = look(platform, library);
            wrong.extend(here.iter().map(|what| format!("{name}: {what}")));
        }
    }
    wrong
}

#[test]
fn a_dictation_held_into_a_profile_without_the_release_box_runs_on_until_an_end_key() {
    let wrong = wrong_on(|platform, library| {
        let [defaults, work] = defaults_and_work(platform, library, lets_go_of_x);
        let mut keyboard = held_through(&defaults, &work);
        // handy-keys on macOS holds the key's press back for the app in
        // front, and its release ends the recording with its text there.
        if (platform, library) != (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) {
            if keyboard.phase() != (true, true) || ended_and_dropped(&keyboard) != (0, 0) {
                return vec![format!("let go of, it doesn't run on: {:?}", keyboard.did)];
            }
            keyboard.press("ctrl+space");
            keyboard.release("ctrl+space");
        }
        if keyboard.phase() != (false, false) || ended_and_dropped(&keyboard) != (1, 0) {
            return vec![format!("it doesn't end with its text: {:?}", keyboard.did)];
        }
        if !the_next_one_works(&mut keyboard) {
            return vec![format!("the next one: {:?}", keyboard.did)];
        }
        Vec::new()
    });
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

#[test]
fn a_dictation_held_into_a_profile_with_the_release_box_ends_with_its_text() {
    let wrong = wrong_on(|platform, library| {
        let [defaults, work] = defaults_and_work(platform, library, ends_with_enter);
        let mut keyboard = held_through(&defaults, &work);
        if keyboard.phase() != (false, false) || ended_and_dropped(&keyboard) != (1, 0) {
            return vec![format!("it doesn't end with its text: {:?}", keyboard.did)];
        }
        if !the_next_one_works(&mut keyboard) {
            return vec![format!("the next one: {:?}", keyboard.did)];
        }
        Vec::new()
    });
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}
