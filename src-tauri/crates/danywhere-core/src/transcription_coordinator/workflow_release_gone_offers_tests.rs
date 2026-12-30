//! "Insert" while a recording runs in a circle no key leads out of with its
//! text (`insert_offer`), on every system with every keyboard library. A key
//! begins none there (`workflow::runnable`); another profile's keys, a command
//! or an end the system doesn't hear lead into one.

use super::*;
use crate::workflow::view::END_NOT_ON_LINUX;

/// The number of the offer that stands for `keyboard` now.
pub(super) fn offered(keyboard: &Keyboard) -> Option<u32> {
    keyboard.clone().offer()
}

/// ⌃X holds, and no other key does anything.
fn a_hold_alone(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    with_lists(platform, library, |settings| {
        settings.start_keys = Vec::new();
        settings.hold_keys = vec![end("x", "ctrl+x")];
        settings.end_keys = Vec::new();
    })
}

/// Its box for letting go after the hold time taken away.
fn without_its_end(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let whole = a_hold_alone(platform, library);
    let gone = release_that(&exits_of(&whole, platform), "ctrl+x", Action::StopRecording);
    without(&whole, &[gone], platform).expect("the page takes the last end away")
}

#[test]
fn a_recording_a_key_ends_offers_nothing() {
    on_every_machine(|platform, library, name| {
        let mut keyboard = Keyboard::new(&a_hold_alone(platform, library), platform, library);
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + HOLD_MS + 100);
        assert_eq!(keyboard.phase(), (true, true), "{name}");
        assert_eq!(offered(&keyboard), None, "{name}: its release ends it");
    });
}

/// The end on ↩ is drawn, but Linux hears no such key during a recording.
#[test]
fn an_end_this_system_does_not_hear_is_none() {
    on_every_machine(|platform, library, name| {
        let settings = with_lists(platform, library, |settings| {
            settings.start_keys = vec![start("start", "ctrl+space")];
            settings.hold_keys = Vec::new();
            settings.end_keys = vec![end("enter", "return")];
        });
        let mut keyboard = Keyboard::new(&settings, platform, library);
        keyboard.press("ctrl+space");
        keyboard.release("ctrl+space");
        let expected = platform == KeyPlatform::Linux;
        assert_eq!(offered(&keyboard).is_some(), expected, "{name}");
        let view = Shown::of(&settings, platform, library).view;
        let says = view.hints.iter().any(|hint| hint.code == END_NOT_ON_LINUX);
        assert_eq!(says, expected, "{name}");
    });
}

/// Where no key is heard at all, a command from outside is how the computer
/// is used: it counts there, and nowhere else.
#[test]
fn a_command_counts_only_where_no_key_is_heard() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    on_every_machine(|platform, library, name| {
        let settings = without_its_end(platform, library);
        let shown = Shown::of(&settings, platform, library);
        let mut keyboard = shown.start.clone();
        keyboard.command(crate::workflow::TOGGLE);
        assert!(keyboard.phase().0, "{name}: the command starts");
        let at = keyboard.at();
        keyboard.state.look_at_offer(at, true);
        assert!(keyboard.state.offering.stands.is_some(), "{name}");
        keyboard.state.look_at_offer(at, false);
        assert_eq!(keyboard.state.offering.stands, None, "{name}");
        keyboard.command(crate::workflow::TOGGLE);
        assert!(!keyboard.phase().0, "{name}: and ends it");
    });
}

/// No key of the workflow runs, since ⌃X could only drop what it records:
/// what a command begins is offered as text, and the command ends it.
#[test]
fn a_command_ends_what_it_began_where_no_key_runs() {
    for decides in [DecidedBy::Rules, DecidedBy::Coordinator] {
        let _back = decides.decides_here();
        on_every_machine(|platform, library, name| {
            let settings = without_its_end(platform, library);
            let mut keyboard = Keyboard::new(&settings, platform, library);
            keyboard.command(crate::workflow::TOGGLE);
            assert!(keyboard.phase().0, "{name}: the command starts");
            assert!(offered(&keyboard).is_some(), "{name}: Insert is offered");
            keyboard.command(crate::workflow::TOGGLE);
            assert!(!keyboard.phase().0, "{name}: the command ends it");
            let kept = keyboard.did.iter().any(|did| did.starts_with("stop_"));
            assert!(kept, "{name}: with its text, {:?}", keyboard.did);
        });
    }
}

/// Every choice of the boxes ⌃X has in its recording taken away that the page
/// takes, none included.
fn whichever_boxes_are_gone(
    whole: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<Keyboard> {
    let exits = exits_of(whole, platform);
    let boxes: Vec<&Exit> = (exits.iter())
        .filter(|exit| matches!(exit.on, On::Time | On::Release))
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+x"))
        .collect();
    let gone = (0..1usize << boxes.len()).map(|picked| {
        let picked = (0..boxes.len()).filter(|at| picked >> at & 1 == 1);
        picked.map(|at| boxes[at].id.clone()).collect::<Vec<_>>()
    });
    gone.filter_map(|gone| without(whole, &gone, platform).ok())
        .map(|settings| Keyboard::new(&settings, platform, library))
        .collect()
}

/// Whether ⌃X, tapped or held, ends the recording that runs with its text.
fn x_ends_it(keyboard: &Keyboard) -> bool {
    [40, HOLD_MS + 100].into_iter().any(|long| {
        let mut keyboard = keyboard.clone();
        keyboard.did.clear();
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + long);
        keyboard.release("ctrl+x");
        keyboard.did.iter().any(|did| did.starts_with("stop_"))
    })
}

/// ⌃X tapped or held, and another profile's keys apply from some moment on,
/// whichever of its boxes are gone in either: once it is up, no recording
/// runs that doesn't show, and one that runs has a key that ends it with its
/// text, or "Insert".
#[test]
fn no_other_profile_leaves_a_recording_unseen_or_without_a_way_to_its_text() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    on_every_machine(|platform, library, name| {
        let whole = a_hold_alone(platform, library);
        let each = whichever_boxes_are_gone(&whole, platform, library);
        assert!(each.len() > 2, "{name}");
        for (from, to) in each.iter().flat_map(|a| each.iter().map(move |b| (a, b))) {
            for (long, moment) in [40, HOLD_MS + 100]
                .into_iter()
                .flat_map(|long| [0, 1, 2].map(|moment| (long, moment)))
            {
                let mut keyboard = from.clone();
                let turn = |keyboard: &mut Keyboard, at: u32| {
                    if at == moment {
                        keyboard.settings = to.settings.clone();
                        keyboard.kept = to.kept.clone();
                        keyboard.at_rest = to.at_rest.clone();
                        keyboard.recording = to.recording.clone();
                        keyboard.states = to.states.clone();
                        keyboard.layer = "work";
                    }
                };
                keyboard.press("ctrl+x");
                turn(&mut keyboard, 0);
                keyboard.until(keyboard.now + long);
                turn(&mut keyboard, 1);
                keyboard.release("ctrl+x");
                turn(&mut keyboard, 2);
                keyboard.until(keyboard.now + 3 * HOLD_MS);
                let (runs, shown) = keyboard.phase();
                let name = format!("{name}, down for {long} ms, moment {moment}");
                assert!(shown || !runs, "{name}: unseen: {:?}", keyboard.did);
                if runs {
                    // Told as the profile changed, with no key's edge since.
                    let (kept, at) = (keyboard.kept.clone(), keyboard.at());
                    keyboard
                        .state
                        .applies_ahead(Some(kept), Some("work".to_string()), at);
                    let way = offered(&keyboard).is_some() || x_ends_it(&keyboard);
                    assert!(way, "{name}: no way to its text: {:?}", keyboard.did);
                }
            }
        }
    });
}

#[path = "workflow_offer_coordinator_decides_tests.rs"]
mod coordinator_decides;
#[path = "workflow_offer_rules_decide_tests.rs"]
mod rules_decide;
