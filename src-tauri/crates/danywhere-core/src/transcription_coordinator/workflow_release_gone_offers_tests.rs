//! "Insert" while a recording runs in a circle no key leads out of with its
//! text (`insert_offer`), and the picture's warning there: what the boxes
//! alone say of a way to the text ([`Drawn::leads_to_text`]), held against
//! both in the random orders of `workflow_release_gone_tests.rs`, and by hand
//! on every system with every keyboard library.

use super::*;
use crate::transcription_coordinator::tests::workflow_taken_down::WorkflowView;

/// The number of the offer that stands for `keyboard` now.
pub(super) fn offered(keyboard: &Keyboard) -> Option<u32> {
    keyboard.clone().offer()
}

/// Whether the picture `view` warns where `drawn` is; `None` where it draws
/// more than one state there, or none.
pub(super) fn warned(view: &WorkflowView, drawn: &Drawn) -> Option<bool> {
    let mut down: Vec<&str> = drawn.down.iter().map(|one| one.combo.as_str()).collect();
    down.sort();
    let mut states = (0u32..).zip(&view.diagram.states).filter(|(_, state)| {
        let mut held: Vec<&str> = state.held.iter().map(String::as_str).collect();
        held.sort();
        state.circle == drawn.circle && held == down
    });
    let (index, _) = states.next()?;
    let warns = view.without_end.iter().any(|one| one.state == index);
    states.next().is_none().then_some(warns)
}

impl Drawn<'_> {
    /// Whether some row of the boxes leads from here to the text of the
    /// recording: by presses heard here, by letting go of keys and by the
    /// hold times of those down. Read off the boxes, one by one.
    pub(super) fn leads_to_text(&self) -> bool {
        type At = (u32, Vec<(String, bool)>);
        let mut open: Vec<At> = vec![(
            self.circle,
            self.down
                .iter()
                .map(|finger| (finger.combo.clone(), finger.passed))
                .collect(),
        )];
        let mut seen: BTreeSet<At> = open.iter().cloned().collect();
        while let Some((circle, down)) = open.pop() {
            let mut next: Vec<At> = Vec::new();
            for (at, _) in down.iter().enumerate() {
                let mut left = down.clone();
                let (combo, _) = left.remove(at);
                let waits = |exit: &&Exit| {
                    exit.from == circle
                        && exit.on == On::Release
                        && main_key(exit.keys.as_deref().unwrap_or("")) == main_key(&combo)
                };
                if !self.exits.iter().any(|exit| waits(&exit)) {
                    next.push((circle, left));
                }
            }
            for exit in self.exits.iter().filter(|exit| exit.from == circle) {
                let keys = exit.keys.as_deref().unwrap_or_default();
                let same = |combo: &str| main_key(combo) == main_key(keys);
                let is_down = down.iter().position(|(combo, _)| same(combo));
                let mut after = down.clone();
                match (&exit.on, is_down) {
                    (On::Press, None) if keys != OTHER_KEY && !self.grey.contains(&exit.id) => {
                        after.push((keys.to_string(), false));
                    }
                    (On::Release, Some(at)) => {
                        after.remove(at);
                    }
                    (On::Time, Some(at)) if !down[at].1 => after[at].1 = true,
                    _ => continue,
                }
                let does = |action: Action| exit.steps.iter().any(|step| step.action == action);
                if does(Action::StopRecording) && !does(Action::StartInstruction) {
                    return true;
                }
                if exit.to != REST {
                    next.push((exit.to, after));
                }
            }
            for one in next {
                if one.1.len() <= 4 && seen.insert(one.clone()) {
                    open.push(one);
                }
            }
        }
        false
    }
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
fn the_last_box_that_ends_a_recording_goes_and_insert_ends_it_once() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    on_every_machine(|platform, library, name| {
        let mut keyboard = Keyboard::new(&without_its_end(platform, library), platform, library);
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + HOLD_MS + 100);
        let turn = offered(&keyboard);
        assert!(turn.is_some(), "{name}: while it is down");
        keyboard.release("ctrl+x");
        assert_eq!(keyboard.phase(), (true, true), "{name}: it runs on");
        let at = keyboard.at();
        keyboard.state.look_at_offer(at, true);
        let turn = keyboard.state.offering.stands.expect("offered");
        keyboard.did.clear();
        for _ in 0..2 {
            let effect = keyboard.state.on_insert_recording(turn);
            keyboard.took(effect);
        }
        assert_eq!(keyboard.did, ["stop_recording as AsSpoken"], "{name}");
        keyboard.state.settle_follow();
        // As the thread looks before it carries the end out.
        let at = keyboard.at();
        keyboard.state.look_at_offer(at, true);
        let over = keyboard.state.offering.stands;
        assert_eq!(over, None, "{name}: over with the recording");
        // The next one has a number of its own.
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + HOLD_MS + 100);
        let at = keyboard.at();
        keyboard.state.look_at_offer(at, true);
        assert!(keyboard
            .state
            .offering
            .stands
            .is_some_and(|now| now != turn));
        assert_eq!(keyboard.state.on_insert_recording(turn), None, "{name}");
    });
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
        let whole = with_lists(platform, library, |settings| {
            settings.start_keys = Vec::new();
            settings.hold_keys = vec![end("x", "ctrl+x")];
            settings.end_keys = vec![end("enter", "return")];
        });
        let gone = release_that(&exits_of(&whole, platform), "ctrl+x", Action::StopRecording);
        let settings = without(&whole, &[gone], platform).expect("the page takes it");
        let mut keyboard = Keyboard::new(&settings, platform, library);
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + HOLD_MS + 100);
        keyboard.release("ctrl+x");
        let expected = platform == KeyPlatform::Linux;
        assert_eq!(offered(&keyboard).is_some(), expected, "{name}");
        let view = Shown::of(&settings, platform, library).view;
        assert_eq!(!view.without_end.is_empty(), expected, "{name}");
    });
}

/// Where no key is heard at all, a command from outside is how the computer
/// is used: it counts there, and nowhere else.
#[test]
fn a_command_counts_only_where_no_key_is_heard_and_is_named_everywhere() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    on_every_machine(|platform, library, name| {
        let settings = without_its_end(platform, library);
        let shown = Shown::of(&settings, platform, library);
        assert!(!shown.view.without_end.is_empty(), "{name}: warned");
        for circle in &shown.view.without_end {
            let commands = &circle.commands;
            assert!(
                commands
                    .iter()
                    .any(|command| command == crate::workflow::TOGGLE),
                "{name}: {commands:?}"
            );
        }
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

/// The box for the hold time taken away where that would show the recording
/// (macOS with handy-keys): held on purpose, its text can be had all the
/// same; tapped, nothing ever shows.
#[test]
fn a_secret_recording_offers_insert_only_once_its_key_is_held() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let whole = a_hold_alone(platform, library);
    let exits = exits_of(&whole, platform);
    let time = exits.iter().find(|exit| exit.on == On::Time).unwrap();
    let settings =
        without(&whole, std::slice::from_ref(&time.id), platform).expect("the page takes it");
    let mut keyboard = Keyboard::new(&settings, platform, library);
    keyboard.press("ctrl+x");
    assert_eq!(offered(&keyboard), None, "it may be a key typed");
    keyboard.until(keyboard.now + HOLD_MS + 100);
    assert_eq!(keyboard.phase(), (true, false));
    assert!(offered(&keyboard).is_some());
    let mut inserted = keyboard.clone();
    let effect = {
        let at = inserted.at();
        inserted.state.look_at_offer(at, true);
        let turn = inserted.state.offering.stands.unwrap();
        inserted.state.on_insert_recording(turn)
    };
    inserted.took(effect);
    assert_eq!(
        inserted.did.last().unwrap(),
        "stop_recording as AsSpoken",
        "{:?}",
        inserted.did
    );
    keyboard.release("ctrl+x");
    assert_eq!(offered(&keyboard), None);
}

/// A hold time that passes leads into a circle without an end, though no key
/// moves: "Insert" comes with it, at that moment.
#[test]
fn insert_comes_with_the_hold_time_that_leads_past_the_last_end() {
    // It looks into the coordinator (the way back).
    let _back = DecidedBy::Coordinator.decides_here();
    on_every_machine(|platform, library, name| {
        if platform == KeyPlatform::Macos && library == KeyboardImplementation::HandyKeys {
            return; // Its hold time is the library's report.
        }
        // ⌃X starts and holds: tapped, ⌃X ends it, held, nothing does.
        let whole = with_lists(platform, library, |settings| {
            settings.start_keys = vec![start("x", "ctrl+x")];
            settings.hold_keys = vec![end("x", "ctrl+x")];
            settings.end_keys = vec![end("x", "ctrl+x")];
        });
        let gone = release_that(&exits_of(&whole, platform), "ctrl+x", Action::StopRecording);
        let settings = without(&whole, &[gone], platform).expect("the page takes it");
        let shown = Shown::of(&settings, platform, library);
        let mut keyboard = shown.start.clone();
        keyboard.press("ctrl+x");
        let at = keyboard.at();
        keyboard.state.look_at_offer(at, true);
        let has_way = keyboard.state.offering.stands.is_none();
        assert_eq!(
            has_way,
            Drawn {
                circle: keyboard.state.follow.circle().expect("in step"),
                down: vec![Finger {
                    combo: "ctrl+x".to_string(),
                    since: 0,
                    passed: false,
                }],
                ..Drawn::of(&shown)
            }
            .leads_to_text(),
            "{name}"
        );
        let due = keyboard.state.offering.look_again.expect("a time runs");
        assert_eq!(due.duration_since(at), Duration::from_millis(HOLD_MS));
        assert_eq!(
            keyboard.state.next_deadline().map(|(at, _)| at),
            Some(due),
            "{name}: the thread wakes for it"
        );
        keyboard.state.look_at_offer(due, true);
        assert_eq!(keyboard.state.offering.look_again, None, "{name}: once");
    });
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
