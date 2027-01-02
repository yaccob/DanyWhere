//! A hold shortcut held past its hold time while another profile's keys take
//! over, and let go of there. By the rules the key that holds the recording
//! keeps the workflow it began in until it goes up, where the other one has no
//! box for that (`switch` in `workflow-rules.json`): the dictation ends with
//! its text, whether a person took that box away in the other profile or not.
//! For the coordinator, the way back, the recording runs on there until an end
//! key ends it. Dropped it never is. On every system with every keyboard
//! library, whatever system the tests run on.

use super::*;
use crate::profiles::Profile;
use crate::workflow::{Action, Exit, TOGGLE};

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
    defaults_and_work_without(platform, library, |exits| {
        vec![exits.iter().find(|exit| gone(exit)).expect("the box")]
    })
}

/// [`defaults_and_work`], where the profile lacks the boxes `gone` chooses.
fn defaults_and_work_without(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    gone: impl Fn(&[Exit]) -> Vec<&Exit>,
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
    let removed = |exit: &Exit| Edit::RemoveExit {
        exit: exit.id.clone(),
    };
    let gone = gone(&defaults.kept.made.workflow.exits);
    let edits = gone.into_iter().map(removed).collect();
    let edit = Edit::Several { edits };
    stored::edit_layer(&mut settings, WORK, &edit, platform).expect("the page takes it");
    stored::settle(&mut settings, platform, None);
    let profile = settings.profiles.iter().find(|profile| profile.id == WORK);
    let values = profile.expect("the profile").values.clone();
    let mut applied = settings.clone();
    stored::followed(&settings, values).apply_to(&mut applied);
    let mut work = Keyboard::new(&applied, platform, library);
    work.layer = WORK;
    // With the profile as it is now.
    let defaults = Keyboard::new(&settings, platform, library);
    assert_ne!(
        work.kept.made.workflow, defaults.kept.made.workflow,
        "the profile's workflow is its own"
    );
    [defaults, work]
}

/// ⌃X goes down while the keys of `from` apply and is held past its hold
/// time; those of `to` take over, and it is let go of.
fn held_through(from: &Keyboard, to: &Keyboard) -> Keyboard {
    let mut keyboard = held_into(from, to);
    keyboard.release("ctrl+x");
    keyboard
}

/// [`held_through`], with ⌃X still down.
fn held_into(from: &Keyboard, to: &Keyboard) -> Keyboard {
    let mut keyboard = from.clone();
    keyboard.press("ctrl+x");
    keyboard.until(keyboard.now + HOLD_MS + 100);
    assert_eq!(keyboard.phase(), (true, true), "held, it records");
    if keyboard.at_the_desk(|desk| desk.profile(Some(to.layer))) {
        return keyboard;
    }
    keyboard.settings = to.settings.clone();
    keyboard.kept = to.kept.clone();
    keyboard.at_rest = to.at_rest.clone();
    keyboard.recording = to.recording.clone();
    keyboard.states = to.states.clone();
    keyboard.layer = to.layer;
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
fn a_dictation_held_into_a_profile_without_the_release_box_ends_where_it_began() {
    let wrong = wrong_on(|platform, library| {
        let [defaults, work] = defaults_and_work(platform, library, lets_go_of_x);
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

/// A command from outside means what it does in the profile in front: it ends
/// the dictation with its text where that has it. Where it doesn't, letting go
/// of the key does, and after the command that does nothing more.
#[test]
fn a_command_ends_a_dictation_held_into_another_profile_that_has_it() {
    let wrong = wrong_on(|platform, library| {
        let mut wrong = Vec::new();
        for drawn in [true, false] {
            let [defaults, work] = without_release_and_command(platform, library, drawn);
            let mut keyboard = held_into(&defaults, &work);
            keyboard.command(TOGGLE);
            let after = (keyboard.phase(), ended_and_dropped(&keyboard));
            keyboard.release("ctrl+x");
            let ended = (keyboard.phase(), ended_and_dropped(&keyboard));
            let over = ((false, false), (1, 0));
            let by_command = if drawn { over } else { ((true, true), (0, 0)) };
            if [after, ended] != [by_command, over] {
                let did = &keyboard.did;
                wrong.push(format!("drawn {drawn}: {after:?}, then {ended:?}, {did:?}"));
            } else if !the_next_one_works(&mut keyboard) {
                wrong.push(format!("drawn {drawn}, the next one: {:?}", keyboard.did));
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

/// [`defaults_and_work`], where the profile also lacks the command that ends a
/// recording, unless it is `drawn` there.
fn without_release_and_command(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    drawn: bool,
) -> [Keyboard; 2] {
    defaults_and_work_without(platform, library, |exits| {
        let release = exits.iter().find(|exit| lets_go_of_x(exit));
        let commands = exits.iter().filter(|exit| {
            let is = exit.on == On::Command && exit.keys.as_deref() == Some(TOGGLE);
            is && exit.from != REST && !drawn
        });
        commands.chain(release).collect()
    })
}

#[test]
fn for_the_coordinator_it_runs_on_in_a_profile_without_the_release_box() {
    // The way back.
    let _back = DecidedBy::Coordinator.decides_here();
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

/// For the coordinator a command from outside meets the dictation in the
/// profile that took over, before or after the key is let go of: it ends it
/// with its text where that profile's circle has the command, and where a
/// person took it away there, the recording runs on until an end key.
#[test]
fn for_the_coordinator_a_command_ends_it_only_where_the_other_profile_has_it() {
    // The way back.
    let _back = DecidedBy::Coordinator.decides_here();
    let wrong = wrong_on(|platform, library| {
        let mut wrong = Vec::new();
        for (drawn, let_go) in [(true, true), (true, false), (false, true), (false, false)] {
            let [defaults, work] = without_release_and_command(platform, library, drawn);
            // Its release ends the recording there, before the command.
            let held_back =
                (platform, library) == (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
            if held_back && let_go {
                continue;
            }
            let mut keyboard = held_into(&defaults, &work);
            if let_go {
                keyboard.release("ctrl+x");
            }
            keyboard.command(TOGGLE);
            let after = (keyboard.phase(), ended_and_dropped(&keyboard));
            let meant = if drawn {
                ((false, false), (1, 0))
            } else {
                ((true, true), (0, 0))
            };
            if !let_go {
                keyboard.release("ctrl+x");
            }
            if !drawn && !held_back {
                keyboard.press("ctrl+space");
                keyboard.release("ctrl+space");
            }
            let ended = (keyboard.phase(), ended_and_dropped(&keyboard));
            if after != meant || ended != ((false, false), (1, 0)) {
                wrong.push(format!(
                    "drawn {drawn}, let go first {let_go}: {after:?}, then {ended:?}, {:?}",
                    keyboard.did
                ));
            } else if !the_next_one_works(&mut keyboard) {
                wrong.push(format!(
                    "drawn {drawn}, let go first {let_go}, the next one: {:?}",
                    keyboard.did
                ));
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}
