//! A hold shortcut whose release box is gone, beside the random orders of
//! `workflow_release_gone_tests.rs`: with a spoken instruction on its own
//! combination (Linux takes no other), pressed while the dictation before it
//! is at work, with a profile's own workflow, changed or left for another
//! profile's in the middle of its recording, moved to another keyboard
//! library or system, and stored without any end by an earlier version.

use super::*;
use crate::profiles::Profile;

const WORK: &str = "work";

/// ⌃X holds, and cuts to a spoken instruction while a recording runs; it may
/// start as well. ⌃Space starts and ends.
fn lists_with_an_instruction_on_the_hold(
    numbers: &mut Numbers,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let (both, enter) = (numbers.below(2) == 0, numbers.below(2) == 0);
    with_lists(platform, library, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        if both {
            settings.start_keys.push(start("too", "ctrl+x"));
        }
        settings.hold_keys = vec![end("x", "ctrl+x")];
        settings.end_keys = vec![end("press", "ctrl+space")];
        if enter {
            settings.end_keys.push(end("enter", "return"));
        }
        settings.instruction_keys = vec![end("instruction", "ctrl+x")];
    })
}

#[test]
fn an_instruction_on_the_hold_shortcut_is_as_drawn_whatever_box_is_gone() {
    as_drawn_on_every_machine(10, 25, lists_with_an_instruction_on_the_hold);
}

/// The boxes for letting go of ⌃X in the recording it starts.
fn releases_of_x(settings: &AppSettings, platform: KeyPlatform) -> Vec<String> {
    exits_of(settings, platform)
        .iter()
        .filter(|exit| exit.on == On::Release && exit.keys.as_deref() == Some("ctrl+x"))
        .map(|exit| exit.id.clone())
        .collect()
}

/// [`a_start_and_a_hold`], with ⌃X a start shortcut too where `both`.
fn lists(platform: KeyPlatform, library: KeyboardImplementation, both: bool) -> AppSettings {
    with_lists(platform, library, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        if both {
            settings.start_keys.push(start("too", "ctrl+x"));
        }
        settings.hold_keys = vec![end("x", "ctrl+x")];
        settings.end_keys = vec![end("press", "ctrl+space"), end("enter", "return")];
    })
}

/// Whether a recording runs once ⌃X was pressed and let go of, and what the
/// keyboard is then; pressed at rest, or while a dictation is at work.
fn after_x(shown: &Keyboard, held: bool, at_work: bool) -> Keyboard {
    let mut keyboard = shown.clone();
    if at_work {
        keyboard.works_on = true;
        for _ in 0..2 {
            keyboard.press("ctrl+space");
            keyboard.release("ctrl+space");
        }
        keyboard.did.clear();
    }
    keyboard.press("ctrl+x");
    if held {
        keyboard.until(keyboard.now + HOLD_MS + 100);
    }
    keyboard.release("ctrl+x");
    if at_work {
        keyboard.works_on = false;
        let next = keyboard.state.on_processing_finished();
        keyboard.took(next);
        keyboard.state.settle_follow();
    }
    keyboard
}

/// ⌃Space ends the recording that runs, once, with its text.
fn space_ends(keyboard: &mut Keyboard, name: &str) {
    assert_eq!(keyboard.phase(), (true, true), "{name}: it runs and shows");
    keyboard.did.clear();
    keyboard.press("ctrl+space");
    keyboard.release("ctrl+space");
    assert_eq!(keyboard.did, [press_end()], "{name}");
    assert_eq!(keyboard.phase(), (false, false), "{name}");
}

/// Whichever of its release boxes are gone, a press while the dictation
/// before it is at work leaves a recording running where the same press at
/// rest does, and none where it doesn't.
#[test]
fn a_press_at_work_leaves_running_what_the_same_press_at_rest_does() {
    on_every_machine(|platform, library, name| {
        for both in [false, true] {
            let whole = lists(platform, library, both);
            let boxes = releases_of_x(&whole, platform);
            let mut each: Vec<Vec<String>> = boxes.iter().map(|one| vec![one.clone()]).collect();
            each.push(Vec::new());
            each.push(boxes);
            for gone in each {
                let Ok(settings) = without(&whole, &gone, platform) else {
                    continue;
                };
                let shown = Keyboard::new(&settings, platform, library);
                for held in [false, true] {
                    let name = format!("{name}, starts too: {both}, {gone:?}, held: {held}");
                    let mut rest = after_x(&shown, held, false);
                    let mut work = after_x(&shown, held, true);
                    assert_eq!(work.phase(), rest.phase(), "{name}: {:?}", work.did);
                    if rest.phase().0 {
                        space_ends(&mut rest, &format!("{name}, at rest"));
                        space_ends(&mut work, &format!("{name}, at work"));
                    }
                }
            }
        }
    });
}

/// What applies while the keys of profile `id` do.
fn applied(settings: &AppSettings, id: &str) -> AppSettings {
    let mut now = settings.clone();
    if let Some(profile) = settings.profiles.iter().find(|profile| profile.id == id) {
        stored::followed(settings, profile.values.clone()).apply_to(&mut now);
    }
    now
}

/// The settings behind `keyboard` become those of `other`, whose layer is
/// `layer`: they were changed, or another profile's keys apply.
fn turn_into(keyboard: &mut Keyboard, other: &Keyboard, layer: &'static str) {
    keyboard.settings = other.settings.clone();
    keyboard.kept = other.kept.clone();
    keyboard.at_rest = other.at_rest.clone();
    keyboard.recording = other.recording.clone();
    keyboard.states = other.states.clone();
    keyboard.layer = layer;
}

/// The box gone in a profile only, and the settings of the layer changed, or
/// left for the other's, while ⌃X is down or after it: the recording ends,
/// once and with its text, and the next one is as drawn in the layer then.
#[test]
fn a_recording_ends_with_its_text_whatever_its_workflow_becomes_meanwhile() {
    on_every_machine(|platform, library, name| {
        let mut settings = lists(platform, library, false);
        let values = ProfileValues::from_settings(&settings);
        settings.profiles.push(Profile::new(WORK, "Work", values));
        stored::settle(&mut settings, platform, None);
        let exit = release_that(
            &exits_of(&settings, platform),
            "ctrl+x",
            Action::StopRecording,
        );
        stored::edit_layer(
            &mut settings,
            WORK,
            &Edit::RemoveExit { exit },
            platform,
        )
        .expect("the page takes it");
        stored::settle(&mut settings, platform, None);
        let [whole, gone] = [DEFAULT_PROFILE_ID, WORK]
            .map(|id| Keyboard::new(&applied(&settings, id), platform, library));
        let runs_on = |shown: &Keyboard| after_x(shown, true, false).phase().0;
        assert!(!runs_on(&whole), "{name}: the defaults stay as they were");
        assert!(runs_on(&gone), "{name}: the profile's box is gone");
        for (from, to, runs_then) in [(&whole, &gone, true), (&gone, &whole, false)] {
            for layer in [DEFAULT_PROFILE_ID, WORK] {
                for while_down in [true, false] {
                    let name = format!(
                        "{name}, to the one that runs on: {runs_then}, now {layer}, \
                         while down: {while_down}"
                    );
                    let mut keyboard = from.clone();
                    keyboard.press("ctrl+x");
                    keyboard.until(keyboard.now + HOLD_MS + 100);
                    if while_down {
                        turn_into(&mut keyboard, to, layer);
                    }
                    keyboard.release("ctrl+x");
                    turn_into(&mut keyboard, to, layer);
                    if keyboard.phase().0 {
                        space_ends(&mut keyboard, &name);
                    } else {
                        let stops = keyboard.did.iter().filter(|did| did.starts_with("stop_"));
                        assert_eq!(stops.count(), 1, "{name}: {:?}", keyboard.did);
                    }
                    let mut next = after_x(&keyboard, true, false);
                    assert_eq!(next.phase().0, runs_then, "{name}: {:?}", next.did);
                    if runs_then {
                        space_ends(&mut next, &format!("{name}, the next one"));
                    }
                }
            }
        }
    });
}

/// Made on one machine, read on another: ⌃X starts there as well, and what
/// it starts can be ended.
#[test]
fn a_workflow_without_the_box_starts_on_every_other_machine_too() {
    on_every_machine(|platform, library, name| {
        for both in [false, true] {
            let whole = lists(platform, library, both);
            let exit = release_that(
                &exits_of(&whole, platform),
                "ctrl+x",
                Action::StopRecording,
            );
            let made = without(&whole, &[exit], platform).expect("the page takes it");
            on_every_machine(|there, with, other| {
                let name = format!("{name} to {other}, starts too: {both}");
                // Only handy-keys on macOS holds a hold shortcut's press back,
                // and starts it secretly: it carries out no open start drawn
                // elsewhere for one, with the box or without it.
                let holds_back = |platform, library| {
                    platform == KeyPlatform::Macos && library == KeyboardImplementation::HandyKeys
                };
                if holds_back(there, with) && !holds_back(platform, library) && !both {
                    return;
                }
                let mut settings = made.clone();
                settings.keyboard_implementation = with;
                stored::settle(&mut settings, there, None);
                let shown = Keyboard::new(&settings, there, with);
                let mut keyboard = shown.clone();
                keyboard.press("ctrl+x");
                keyboard.until(keyboard.now + HOLD_MS + 100);
                assert!(keyboard.phase().0, "{name}: starts, {:?}", keyboard.did);
                assert_eq!(keyboard.phase(), (true, true), "{name}: shows");
                keyboard.release("ctrl+x");
                space_ends(&mut keyboard, &name);
            });
        }
    });
}

/// Stored by an earlier version, whose page took the last end away: its key
/// starts, and cancelling ends the recording and leaves the key working.
#[test]
fn a_stored_workflow_without_any_end_can_still_be_cancelled() {
    on_every_machine(|platform, library, name| {
        let whole = lists(platform, library, false);
        let exit = release_that(&exits_of(&whole, platform), "ctrl+x", Action::StopRecording);
        let mut settings = without(&whole, &[exit], platform).expect("the page takes it");
        // The other ends, taken out of the stored value itself.
        let ends: Vec<String> = exits_of(&settings, platform)
            .iter()
            .filter(|exit| {
                let mut steps = exit.steps.iter();
                exit.on == On::Press && steps.any(|step| step.action == Action::StopRecording)
            })
            .map(|exit| exit.id.clone())
            .collect();
        let defaults = settings.default_values.as_mut().expect("the defaults");
        let stored = defaults.workflow.as_mut().expect("their workflow");
        stored["exits"]
            .as_array_mut()
            .expect("its boxes")
            .retain(|exit| !ends.iter().any(|id| exit["id"] == id.as_str()));
        settings.workflow = defaults.workflow.clone();
        stored::settle(&mut settings, platform, None);
        let mut keyboard = Keyboard::new(&settings, platform, library);
        for _ in 0..2 {
            keyboard = after_x(&keyboard, true, false);
            assert_eq!(keyboard.phase(), (true, true), "{name}: {:?}", keyboard.did);
            keyboard.cancel();
            assert_eq!(keyboard.phase(), (false, false), "{name}");
        }
    });
}
