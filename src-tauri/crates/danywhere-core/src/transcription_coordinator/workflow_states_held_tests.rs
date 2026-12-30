//! A key that is down while the profile changes: its release comes, and it
//! is let go of then, whatever the other profile's keys do meanwhile. And one
//! whose release ends a recording that another key began.

use super::*;

/// The key that switched is down while the shortcuts change, also over a
/// change of the profile: its release comes, and it is let go of then.
#[test]
fn the_switching_key_stays_registered_until_it_goes_up() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        // No box waits for it in the circle it leads to.
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, "ctrl+f8", REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let mut settings = edited(&settings, WORK, own, platform);
        settings.hold_threshold_ms = HOLD_MS;
        let mut desk = Desk::new(&settings, platform, library);
        desk.press(SWITCH);
        assert_eq!(desk.keys(), ["ctrl+f8", SWITCH], "{name}");
        desk.release(SWITCH);
        assert_eq!(desk.keys(), ["ctrl+f8"], "{name}");
        desk.tap("ctrl+f8");
        desk.press(SWITCH);
        desk.profile(Some(WORK));
        desk.release(SWITCH);
        desk.profile(None);
        assert_eq!(desk.keys(), ["ctrl+f8"], "{name}");
        desk.tap("ctrl+f8");
        desk.tap(SWITCH);
        assert_eq!(desk.keys(), ["ctrl+f8"], "{name}: pressed anew");
    });
}

/// A state lasts while its key is down. The profile changes meanwhile to one
/// that doesn't know the key, and a dictation is made there: the key's
/// release still comes, so the state is over in the first profile, and the
/// key works there as before.
#[test]
fn a_held_state_is_over_though_another_profile_dictates_before_its_key_goes_up() {
    everywhere(|platform, library, name| {
        // Work has the factory's boxes, the defaults switch besides.
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&factory(platform, library), WORK, own, platform);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        // Let go of during the dictation, or after it.
        for during in [true, false] {
            let name = format!("{name}, let go of during the dictation: {during}");
            let is_registered = |desk: &Desk| desk.keys().iter().any(|key| key == SWITCH);
            let mut desk = Desk::new(&settings, platform, library);
            desk.press(SWITCH);
            let two = desk.circle();
            assert_ne!(two, REST, "{name}");
            desk.profile(Some(WORK));
            desk.commanded(crate::workflow::TOGGLE);
            assert!(desk.records(), "{name}");
            assert!(is_registered(&desk), "{name}: taken off while down");
            if during {
                desk.release(SWITCH);
                assert!(desk.records(), "{name}: the dictation goes on");
            }
            desk.commanded(crate::workflow::TOGGLE);
            assert!(!desk.records(), "{name}");
            if !during {
                assert!(is_registered(&desk), "{name}: taken off after it");
                desk.release(SWITCH);
            }
            assert!(
                !is_registered(&desk),
                "{name}: up, and Work has no such key"
            );
            desk.profile(None);
            assert_eq!(desk.circle(), REST, "{name}: nothing holds the state");
            desk.press(SWITCH);
            assert_eq!(desk.circle(), two, "{name}: pressed anew");
            desk.release(SWITCH);
            assert_eq!(desk.circle(), REST, "{name}");
        }
    });
}

/// A state its key leads out of as it goes up is over soon: nobody is told of
/// it on the overlay. One that stays when the key goes up is no such state.
#[test]
fn a_state_passes_only_while_the_key_that_ends_it_is_down() {
    everywhere(|platform, library, name| {
        for lasts in [true, false] {
            let name = format!("{name}, lasts while the key is down: {lasts}");
            let back = match lasts {
                true => exit(TWO, On::Release, SWITCH, REST_),
                false => exit(TWO, On::Press, "ctrl+f8", REST_),
            };
            let edits = vec![
                exit(REST_, On::Press, SWITCH, TWO),
                back,
                // Goes up in the state it was pressed in.
                exit(TWO, On::Press, "ctrl+f7", TWO),
                exit(TWO, On::Release, "ctrl+f7", TWO),
            ];
            let settings = factory(platform, library);
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let mut desk = Desk::new(&settings, platform, library);
            assert!(!desk.passes(), "{name}: rest");
            desk.press(SWITCH);
            assert_ne!(desk.circle(), REST, "{name}");
            assert_eq!(desk.passes(), lasts, "{name}");
            desk.tap("ctrl+f7");
            assert_eq!(desk.passes(), lasts, "{name}: another key");
            desk.release(SWITCH);
            assert_eq!(desk.circle() == REST, lasts, "{name}");
            assert!(!desk.passes(), "{name}: up");
        }
    });
}

/// A state made to complete a workflow, which only waits for the keys an end
/// left down, needs no rule of its own: it passes by those keys, and is over
/// for whoever asks once they are up.
#[test]
fn a_state_that_only_waits_passes_by_the_keys_down_alone() {
    let asked = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let kept = KeptWorkflows::new().of(&settings, platform, library);
        let circles = kept.made.workflow.circle_numbers();
        for circle in circles.into_iter().filter(|one| kept.only_waits(*one)) {
            let mut out = kept.made.workflow.exits_from(circle);
            let ends = out.find(|exit| exit.on == On::Release && exit.to != circle);
            let keys = ends.and_then(|exit| exit.keys.clone()).expect("a release");
            assert!(kept.passes(circle, &[keys]), "{name}, {circle}");
            assert!(!kept.passes(circle, &[]), "{name}, {circle}: all up");
            asked.set(asked.get() + 1);
        }
    });
    assert!(asked.get() > 0, "no workflow has such a state");
}

/// The key that ended a dictation is still down when the profile changes to
/// one that has no such key: once it went up it is typed there again, and
/// back in the first profile it ends the next dictation at once.
#[test]
fn a_key_that_ended_a_dictation_is_heard_going_up_in_another_profile() {
    everywhere(|platform, library, name| {
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&factory(platform, library), WORK, own, platform);
        let known = known(&settings, platform);
        let edits = staying(&known, "e", "t");
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        // Alone, or after the key that switched back meanwhile.
        for alone in [true, false] {
            let name = format!("{name}, alone: {alone}");
            let mut desk = Desk::new(&settings, platform, library);
            desk.tap(SWITCH);
            let two = desk.circle();
            desk.tap("e");
            desk.press("t");
            assert!(!desk.records(), "{name}");
            let did = desk.did();
            assert_eq!(did.len(), 2, "{name}: {did:?}");
            if !alone {
                desk.press(SWITCH);
                assert_eq!(desk.circle(), REST, "{name}");
            }
            desk.profile(Some(WORK));
            if !alone {
                desk.release(SWITCH);
            }
            desk.release("t");
            desk.reached();
            desk.tap("t");
            assert_eq!(desk.reached(), ["t"], "{name}: typed in Work");
            desk.profile(None);
            if !alone {
                desk.tap(SWITCH);
            }
            assert_eq!(desk.circle(), two, "{name}");
            desk.tap("e");
            desk.tap("t");
            assert_eq!(desk.did(), did, "{name}: as the first time");
            assert_eq!(desk.differed(), 0, "{name}");
        }
    });
}

/// The same for the key that goes on to an instruction, where the other
/// profile has another key for it: the command from outside ended the
/// instruction with the key down.
#[test]
fn an_instruction_key_is_heard_going_up_in_another_profile() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let instructs = exits(&settings, platform).into_iter().find(|exit| {
            let starts = |step: &WorkflowStep| step.action == Action::StartInstruction;
            exit.from == known.free && exit.on == On::Press && exit.steps.iter().any(starts)
        });
        let instructs = instructs.expect("an instruction key").keys.unwrap();
        let own = vec![
            Edit::SetHoldMs { ms: 700 },
            Edit::RenameKey {
                from: instructs.clone(),
                to: "ctrl+f7".to_string(),
            },
        ];
        let settings = edited(&settings, WORK, own, platform);
        let edits = staying(&known, "t", "t");
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let instructed = |desk: &mut Desk| {
            desk.did();
            desk.tap(&known.key);
            desk.press(&instructs);
            assert!(desk.records(), "{name}");
            desk.commanded(crate::workflow::TOGGLE);
            assert!(!desk.records(), "{name}");
            desk.did()
        };
        let mut desk = Desk::new(&settings, platform, library);
        let did = instructed(&mut desk);
        assert_eq!(did.len(), 3, "{name}: {did:?}");
        desk.profile(Some(WORK));
        desk.release(&instructs);
        let still = desk.keys().contains(&instructs);
        assert!(!still, "{name}: {instructs} is up, and Work has another");
        desk.profile(None);
        assert_eq!(instructed(&mut desk), did, "{name}: as the first time");
        desk.release(&instructs);
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

/// A key held for its hold time leads on: also where another profile's keys
/// applied for a while meanwhile, one of them was used there, and no key
/// moves once the first profile's apply again.
#[test]
fn a_hold_time_passes_after_another_profile_was_used_meanwhile() {
    everywhere(|platform, library, name| {
        let own = vec![Edit::SetHoldMs { ms: 700 }];
        let settings = edited(&factory(platform, library), WORK, own, platform);
        let start = known(&settings, platform).key;
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            exit(TWO, On::Time, SWITCH, THREE),
            exit(THREE, On::Press, "ctrl+f8", REST_),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        // The hold time passes in the first profile, or in the other one.
        for away in [0, 2 * HOLD_MS] {
            let name = format!("{name}, {away} ms away");
            let mut desk = Desk::new(&settings, platform, library);
            desk.press(SWITCH);
            let while_held = desk.circle();
            desk.profile(Some(WORK));
            desk.shared.app().opens = false;
            desk.tap(&start);
            desk.until(desk.now + away);
            desk.profile(None);
            desk.until(desk.now + 2 * HOLD_MS);
            assert_ne!(desk.circle(), while_held, "{name}: held for long");
            assert_eq!(desk.keys(), ["ctrl+f8", SWITCH], "{name}");
            desk.release(SWITCH);
            assert_eq!(desk.keys(), ["ctrl+f8"], "{name}");
        }
    });
}

/// A key first pressed during a recording begun in a circle beside rest,
/// whose box only leads on to a circle where the key's release ends the
/// recording: it is registered while its box may be taken, on every system
/// with every keyboard library, and ends the recording as it is drawn.
#[test]
fn a_key_pressed_in_the_recording_ends_it_going_up() {
    let wrong = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        for by in ["ctrl+f7", "t"] {
            let mut edits = staying(&known, "ctrl+f8", "ctrl+f6");
            let down = Target::New(3);
            edits.push(exit(THREE, On::Press, by, down));
            edits.push(letting_go(down, by, TWO, &known.end));
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let mut wrong = wrong.borrow_mut();
            let mut desk = Desk::new(&settings, platform, library);
            desk.tap(SWITCH);
            let two = desk.circle();
            let in_two = desk.keys();
            // Twice, since nothing may be left of the first time.
            for round in 0..2 {
                desk.tap("ctrl+f8");
                desk.did();
                desk.press(by);
                let runs_on = desk.records();
                desk.release(by);
                let (did, reached) = (desk.did(), desk.reached());
                let as_drawn = did == [stopped(&known, &settings, platform)]
                    && reached.is_empty()
                    && desk.keys() == in_two;
                if !runs_on || !as_drawn || desk.circle() != two || desk.differed() != 0 {
                    wrong.push(format!("{name}, {by}, {round}: {did:?}, {reached:?}"));
                }
            }
        }
    });
    let wrong = wrong.into_inner();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The key held in a circle ends, going up, the recording another key began
/// there: it is registered from its press on, on every system, and its
/// release ends the recording once, however long X11 repeats the key before.
#[test]
fn the_key_that_holds_a_circle_ends_a_recording_begun_in_it_going_up() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Release, SWITCH, REST_),
            doing(
                exit(TWO, On::Press, "ctrl+f8", THREE),
                &[Action::StartRecording],
            ),
            letting_go(THREE, SWITCH, REST_, &known.end),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let (_, grey, differs) = played(&settings, platform, library);
        assert_eq!((grey, differs), (0, Vec::new()), "{name}");
        // The key that began it let go of before, or still down.
        for began_up in [true, false] {
            let mut desk = Desk::new(&settings, platform, library);
            desk.press(SWITCH);
            desk.press("ctrl+f8");
            if began_up {
                desk.release("ctrl+f8");
            }
            desk.until(desk.now + 1_000);
            assert!(desk.records(), "{name}");
            let binding = desk.binding_of(SWITCH).expect("heard");
            for _ in 0..3 {
                desk.edge(&binding, SWITCH, false);
                desk.now += 1;
                desk.edge(&binding, SWITCH, true);
                desk.until(desk.now + 100);
                assert!(desk.records(), "{name}: a repeat ends nothing");
            }
            desk.release(SWITCH);
            assert!(!desk.records(), "{name}, {began_up}");
            let expected = [STARTS.to_string(), stopped(&known, &settings, platform)];
            assert_eq!(desk.did(), expected, "{name}, {began_up}");
            if !began_up {
                desk.release("ctrl+f8");
            }
            assert_eq!(desk.circle(), REST, "{name}, {began_up}");
            assert_eq!(desk.did(), Vec::<String>::new(), "{name}, {began_up}");
            assert_eq!(desk.differed(), 0, "{name}, {began_up}");
        }
    });
}

#[path = "workflow_let_go_tests.rs"]
mod let_go;

#[path = "workflow_elsewhere_tests.rs"]
mod elsewhere;

/// A key goes up while another profile applies, where its own workflow would
/// begin a recording with that, or would have by its hold time: nothing
/// begins, and that workflow is in the circle the key was pressed in, where
/// the key does what it did before.
#[test]
fn a_key_let_go_of_elsewhere_leaves_its_workflow_in_the_circle_it_was_in() {
    const KEY: &str = "ctrl+f8";
    const FOUR: Target = Target::New(3);
    everywhere(|platform, library, name| {
        for held in [false, true] {
            let name = format!("{name}, held {held}");
            let settings = factory(platform, library);
            let known = known(&settings, platform);
            let begins = if held { On::Time } else { On::Release };
            let mut edits = vec![
                exit(REST_, On::Press, SWITCH, TWO),
                exit(TWO, On::Press, SWITCH, REST_),
                exit(TWO, On::Press, KEY, THREE),
                doing(exit(THREE, begins, KEY, FOUR), &[Action::StartRecording]),
                ending(FOUR, &known.key, TWO, &known.end),
            ];
            if held {
                edits.push(letting_go(FOUR, KEY, TWO, &known.end));
                edits.push(exit(THREE, On::Release, KEY, TWO));
            }
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let own = vec![Edit::SetHoldMs { ms: 700 }];
            let settings = edited(&settings, WORK, own, platform);
            let mut desk = Desk::new(&settings, platform, library);
            desk.tap(SWITCH);
            let two = desk.circle();
            desk.did();
            desk.press(KEY);
            desk.profile(Some(WORK));
            desk.until(desk.now + 3 * HOLD_MS);
            desk.release(KEY);
            desk.until(desk.now + 1_000);
            assert_eq!(desk.did(), [""; 0], "{name}: nothing begins");
            desk.profile(None);
            assert_eq!(desk.circle(), two, "{name}: back");
            desk.press(KEY);
            if held {
                desk.until(desk.now + 3 * HOLD_MS);
            } else {
                desk.release(KEY);
                desk.until(desk.now + 1_000);
            }
            assert!(desk.records(), "{name}: the key begins one");
        }
    });
}
