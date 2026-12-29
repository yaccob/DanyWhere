//! The evaluator on the ways the rules were written with
//! (`tests/rules_cases.json`), and on what no way there has.

use serde_json::Value;

use super::super::diagram::main_key;
use super::super::tests::{ending, exit};
use super::*;

/// Where a run is, for a test that hands it one event after the other.
struct Run {
    evaluator: Evaluator,
    place: Place,
    now_ms: u64,
}

impl Run {
    fn of(workflow: &Workflow) -> Self {
        Self {
            evaluator: Evaluator::of(workflow),
            place: Place::rest(),
            now_ms: 1_000,
        }
    }

    /// `event` a moment after the last one.
    fn does(&mut self, event: Happening) -> Answer {
        self.now_ms += 1;
        let answer = self.evaluator.step(&self.place, &event, self.now_ms);
        self.place = answer.place.clone();
        answer
    }

    fn press(&mut self, keys: &str) -> Answer {
        self.does(Happening::Press(keys.to_string()))
    }

    fn release(&mut self, keys: &str) -> Answer {
        self.does(Happening::Release(keys.to_string()))
    }

    /// The hold time of `keys` passes, and no other one, whatever the clock
    /// says.
    fn hold(&mut self, keys: &str) -> Answer {
        self.does(Happening::Hold(keys.to_string()))
    }

    fn down(&self) -> Vec<&str> {
        let down = self.place.down.iter();
        down.map(|down| down.keys.as_str()).collect()
    }
}

/// What the acts do, by the names of the file.
fn acts(answer: &Answer) -> Vec<&str> {
    let acts = answer.acts.iter();
    acts.map(|act| act.step.action.name()).collect()
}

fn workflow_of(exits: Vec<Exit>) -> Workflow {
    Workflow {
        exits,
        ..Workflow::new(300)
    }
}

/// Space starts a recording, tapped or held; the key goes up into 2.
fn space() -> Workflow {
    let record = || vec![Step::of(Action::StartRecording)];
    workflow_of(vec![
        exit("start", 0, On::Press, Some("space"), 1, record()),
        exit("tapped", 1, On::Release, Some("space"), 2, vec![]),
        exit("held", 1, On::Time, Some("space"), 3, vec![]),
        exit("end", 2, On::Press, Some("space"), 4, ending()),
        exit("up", 4, On::Release, Some("space"), 0, vec![]),
        exit("let go", 3, On::Release, Some("space"), 0, ending()),
    ])
}

/// Every way of every case that has no dictation at work at its beginning.
#[test]
fn every_way_the_rules_were_written_with_goes_as_it_says() {
    let cases: Value = serde_json::from_str(include_str!("../tests/rules_cases.json")).unwrap();
    let factory: Value = serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    let mut counts = Vec::new();
    for case in cases["cases"].as_array().unwrap() {
        if case["at_work"] == true {
            continue;
        }
        let mut stored = factory.clone();
        if let Some(exits) = case.get("exits") {
            stored["exits"] = exits.clone();
        }
        let workflow = Workflow::from_json(&stored).unwrap();
        let ways = case["ways"].as_array().unwrap();
        for (nr, way) in ways.iter().enumerate() {
            let mut run = Run::of(&workflow);
            for moved in way.as_array().unwrap() {
                let name = format!("{}, way {nr}, {moved}", case["workflow"]);
                let keys = moved["keys"].as_str().unwrap_or_default();
                let keys = if keys == OTHER_KEY { "f19" } else { keys };
                let answer = match moved["on"].as_str().unwrap() {
                    "press" => run.press(keys),
                    "release" => run.release(keys),
                    "time" => run.hold(keys),
                    "cancel" => run.does(Happening::Cancel),
                    "fail" => run.does(Happening::Fail),
                    "reset" => run.does(Happening::Reset),
                    "away" => run.does(Happening::Away),
                    "edit" => run.does(Happening::Edit),
                    on => panic!("{on}"),
                };
                assert_eq!(answer.refused, None, "{name}");
                let mut down: Vec<String> = run.down().into_iter().map(main_key).collect();
                down.sort();
                let expected = moved["down"].as_array().unwrap().iter();
                let mut expected: Vec<String> = expected
                    .map(|keys| main_key(keys.as_str().unwrap()))
                    .collect();
                expected.sort();
                assert_eq!(down, expected, "{name}");
                if let Some(state) = moved["state"].as_u64() {
                    assert_eq!(u64::from(run.place.state), state, "{name}");
                }
                if let Some(recording) = moved.get("recording") {
                    let recording: Recording = serde_json::from_value(recording.clone()).unwrap();
                    let state = run.place.state;
                    assert!(run.evaluator.recording(state) == recording, "{name}");
                }
            }
            assert!(run.evaluator.is_rest(&run.place), "{way}");
        }
        counts.push(ways.len());
    }
    assert_eq!(counts, [7, 38, 40, 10, 3, 5, 4]);
}

/// The ways of the reports of the keys, by what the workflow hears of them.
#[test]
fn what_the_workflow_hears_of_the_keys_leads_where_the_rules_say() {
    let file: Value = serde_json::from_str(include_str!("../tests/rules_cases.json")).unwrap();
    let factory: Value = serde_json::from_str(include_str!("../factory-macos.json")).unwrap();
    let workflow = |name: &str| {
        let mut stored = factory.clone();
        let mut cases = file["cases"].as_array().unwrap().iter();
        let case = cases.find(|case| case["workflow"] == name).unwrap();
        if let Some(exits) = case.get("exits") {
            stored["exits"] = exits.clone();
        }
        Workflow::from_json(&stored).unwrap()
    };
    let reports = file["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 9);
    for report in reports {
        let mut run = Run::of(&workflow(report["workflow"].as_str().unwrap()));
        let mut texts = 0;
        // The key whose release or hold time is over once nothing is said.
        let mut last = "";
        // A release counts at the moment the key went up, however long it
        // waited.
        let mut up_ms = 0;
        for moment in report["way"].as_array().unwrap() {
            let name = format!("{}, {moment}", report["why"]);
            run.now_ms = moment["at_ms"].as_u64().unwrap();
            let keys = moment["keys"].as_str().unwrap_or(last);
            let heard: Vec<&str> = moment["hears"]
                .as_array()
                .unwrap()
                .iter()
                .map(|heard| heard.as_str().unwrap())
                .collect();
            let events = match heard.as_slice() {
                // The key that is known to be pressed anew says it by itself.
                ["release", "press"] if keys == last => vec![Happening::PressAnew(keys.into())],
                [] if moment["repeat"] == "no" => vec![Happening::PressAnew(keys.into())],
                heard => heard
                    .iter()
                    .map(|heard| match *heard {
                        "press" => Happening::Press(keys.into()),
                        "release" if moment["report"] == "down" => Happening::Release(last.into()),
                        "release" => Happening::Release(keys.into()),
                        "time" => Happening::TimePassed,
                        "cancel" => Happening::Cancel,
                        heard => panic!("{heard}"),
                    })
                    .collect(),
            };
            if moment["report"] == "up" {
                up_ms = run.now_ms;
            }
            for event in events {
                let at_ms = match event {
                    Happening::Release(_) => up_ms,
                    _ => run.now_ms,
                };
                let answer = run.evaluator.step(&run.place, &event, at_ms);
                texts += acts(&answer).iter().filter(|act| **act == "insert").count();
                run.place = answer.place;
            }
            assert_eq!(moment["state"], run.place.state, "{name}");
            assert_eq!(moment["texts"], texts, "{name}");
            if moment.get("keys").is_some() {
                last = keys;
            }
        }
    }
}

#[test]
fn a_tap_and_a_hold_start_and_end_a_recording() {
    let workflow = space();
    let mut run = Run::of(&workflow);
    assert_eq!(acts(&run.press("space")), ["start_recording"]);
    assert_eq!(run.release("space").taken, ["tapped"]);
    let end = run.press("space");
    assert_eq!(
        acts(&end),
        ["stop_recording", "recognize", "history", "insert"]
    );
    assert!(end
        .acts
        .iter()
        .all(|act| act.exit.as_deref() == Some("end")));
    assert!(!run.evaluator.is_rest(&run.place), "Space is down");
    run.release("space");
    assert!(run.evaluator.is_rest(&run.place));

    let next = run.press("space").next_hold.unwrap();
    assert_eq!(
        (next.keys.as_str(), next.at_ms),
        ("space", run.now_ms + 300)
    );
    assert_eq!(run.hold("space").taken, ["held"]);
    assert_eq!(run.release("space").taken, ["let go"]);
}

/// The hold time that passed before a release nobody told of counts first.
#[test]
fn a_release_after_the_hold_time_is_a_long_one() {
    let workflow = space();
    for (after_ms, taken) in [(299, vec!["tapped"]), (300, vec!["held", "let go"])] {
        let mut run = Run::of(&workflow);
        run.press("space");
        run.now_ms += after_ms - 1;
        assert_eq!(run.release("space").taken, taken, "{after_ms} ms");
    }
}

/// No exit names what becomes of a secret recording when its key goes up or
/// another one is pressed: it goes, the key held back is the app's in front,
/// and the other key counts where the workflow is then.
#[test]
fn a_secret_recording_no_exit_ends_is_dropped_and_its_key_handed_on() {
    let secret = || vec![Step::of(Action::StartSecret)];
    let workflow = workflow_of(vec![
        exit("start", 0, On::Press, Some("alt+space"), 1, secret()),
        exit("f9", 0, On::Press, Some("f9"), 2, vec![]),
        exit("f9 up", 2, On::Release, Some("f9"), 0, vec![]),
    ]);
    let handed_on = |answer: &Answer| {
        assert_eq!(acts(answer), ["discard_recording", "pass_key"]);
        assert!(answer.acts.iter().all(|act| act.exit.is_none()));
        assert_eq!(answer.acts[1].step.key.as_deref(), Some("alt+space"));
    };
    let mut run = Run::of(&workflow);
    run.press("alt+space");
    let up = run.release("alt+space");
    handed_on(&up);
    assert!(run.evaluator.is_rest(&run.place));

    for (keys, taken, state) in [("a", vec![], 0), ("f9", vec!["f9"], 2)] {
        run = Run::of(&workflow);
        run.press("alt+space");
        let other = run.press(keys);
        handed_on(&other);
        assert_eq!(other.taken, taken);
        assert_eq!(other.to_app, taken.is_empty(), "{keys}");
        assert_eq!(run.place.state, state);
        assert!(run.release("alt+space").acts.is_empty());
    }
    // A key that didn't begin it drops nothing by going up.
    let mut run = Run::of(&workflow);
    run.press("f9");
    run.place.state = 1;
    assert!(run.release("f9").acts.is_empty());
    assert_eq!(run.place.state, 1);
}

/// Two keys typed one after the other, the second before the first is up and
/// both with Shift: the modifiers went with the first one to the app in front,
/// so the second is no combination of the workflow's without them.
#[test]
fn the_modifiers_of_a_key_that_was_typed_name_no_other_combination() {
    let secret = || vec![Step::of(Action::StartSecret)];
    let mut both = secret();
    both.insert(0, Step::of(Action::DiscardRecording));
    let mut drawn = vec![
        exit("space", 0, On::Press, Some("shift+space"), 1, secret()),
        exit("return", 0, On::Press, Some("return"), 2, secret()),
        exit(
            "held",
            1,
            On::Time,
            Some("shift+space"),
            3,
            vec![Step::of(Action::RevealRecording)],
        ),
        exit(
            "ends",
            3,
            On::Press,
            Some("return"),
            0,
            vec![Step::of(Action::StopRecording)],
        ),
    ];
    // Also where the other key has an exit of its own there.
    for own_exit in [false, true] {
        if own_exit {
            drawn.push(exit("anew", 1, On::Press, Some("return"), 2, both.clone()));
        }
        let workflow = workflow_of(drawn.clone());
        let mut run = Run::of(&workflow);
        run.press("shift+space");
        let other = run.press("shift+return");
        assert!(other.taken.is_empty() && other.to_app, "{:?}", other.taken);
        assert_eq!(acts(&other), ["discard_recording", "pass_key"]);
        assert_eq!(run.place.state, 0);

        // Once it was held it is the workflow's, and so is what follows.
        let mut run = Run::of(&workflow);
        run.press("shift+space");
        run.hold("shift+space");
        assert_eq!(run.press("shift+return").taken, ["ends"]);
    }
}

/// The library that holds a key back says itself whether it was a tap.
#[test]
fn no_clock_counts_for_a_key_that_is_held_back() {
    let workflow = space();
    let mut run = Run::of(&workflow);
    let pressed = run.does(Happening::PressHeldBack("space".to_string()));
    assert_eq!(pressed.taken, ["start"]);
    assert_eq!(pressed.next_hold, None);
    run.now_ms += 10_000;
    assert_eq!(run.release("space").taken, ["tapped"]);
    run.press("space");
    run.release("space");
    run.does(Happening::PressHeldBack("space".to_string()));
    assert_eq!(run.hold("space").taken, ["held"]);
    assert_eq!(run.release("space").taken, ["let go"]);
}

/// The text is post-processed with the instruction, not before it.
#[test]
fn a_post_processing_before_a_spoken_instruction_is_no_action() {
    let steps = |actions: &[Action]| actions.iter().cloned().map(Step::of).collect();
    let cut = [
        Action::StopRecording,
        Action::Recognize,
        Action::PostProcess,
        Action::StartInstruction,
    ];
    let workflow = workflow_of(vec![
        exit(
            "start",
            0,
            On::Press,
            Some("a"),
            1,
            steps(&[Action::StartRecording]),
        ),
        exit("cut", 1, On::Release, Some("a"), 2, steps(&cut)),
    ]);
    let mut run = Run::of(&workflow);
    run.press("a");
    let cut = run.release("a");
    assert_eq!(
        acts(&cut),
        ["stop_recording", "recognize", "start_instruction"]
    );
    assert_eq!(run.evaluator.records(2), StatePhase::Instruction);
}

/// A hold time whose exit counts as not drawn hasn't passed: once the exit
/// counts it does, if the key is still down.
#[test]
fn a_hold_time_left_out_passes_once_its_exit_counts() {
    let workflow = space();
    let evaluator = Evaluator::of(&workflow);
    let place = evaluator.step(&Place::rest(), &Happening::Press("space".into()), 0);
    let left_out = |exit: &Exit| exit.id == "held";
    let time = Happening::TimePassed;
    let waits = evaluator.step_without(&place.place, &time, 1_000, left_out);
    assert!(waits.taken.is_empty());
    assert_eq!(waits.next_hold, None);
    assert_eq!(waits.place.state, 1);
    let next = evaluator.next_hold(&waits.place).unwrap();
    assert_eq!(next.at_ms, 300);
    assert_eq!(evaluator.step(&waits.place, &time, 1_000).taken, ["held"]);
}

/// A state lasts while ⌃F9 is down. Up and down again during a recording that
/// began there, the key brings the state back; up when the recording ends, the
/// state is over.
#[test]
fn a_state_that_lasts_while_a_key_is_down_goes_with_it_during_a_recording() {
    let record = || vec![Step::of(Action::StartRecording)];
    let stop = || vec![Step::of(Action::StopRecording)];
    let workflow = workflow_of(vec![
        exit("in", 0, On::Press, Some("ctrl+f9"), 1, vec![]),
        exit("out", 1, On::Release, Some("ctrl+f9"), 0, vec![]),
        exit("t", 1, On::Press, Some("t"), 2, record()),
        exit("t ends", 2, On::Press, Some("t"), 1, stop()),
    ]);
    let evaluator = Evaluator::of(&workflow);
    for cancels in [false, true] {
        for again in [false, true] {
            let what = format!("cancels {cancels}, again {again}");
            let mut run = Run::of(&workflow);
            run.press("ctrl+f9");
            run.press("t");
            run.release("t");
            assert_eq!(evaluator.keys_of_the_origin(&run.place).count(), 0);
            run.release("ctrl+f9");
            let keys: Vec<&str> = evaluator.keys_of_the_origin(&run.place).collect();
            assert_eq!(keys, ["ctrl+f9"], "{what}");
            if again {
                let pressed = run.press("ctrl+f9");
                assert!(!pressed.to_app && pressed.taken.is_empty(), "{what}");
                assert_eq!(run.place.state, 2, "{what}: it records on");
            }
            match cancels {
                true => run.does(Happening::Cancel),
                false => run.press("t"),
            };
            assert_eq!(run.place.state, u32::from(again), "{what}");
            if again {
                assert_eq!(run.release("ctrl+f9").taken, ["out"], "{what}");
            }
            assert_eq!(run.place.state, 0, "{what}");
        }
    }
}

/// A cancel leads back to the state the recording began in, with the keys
/// still down in it: their release leads on from there, also one that came
/// during the recording.
#[test]
fn a_cancelled_recording_leads_back_with_the_keys_it_found_down() {
    let record = || vec![Step::of(Action::StartRecording)];
    let workflow = workflow_of(vec![
        exit("in", 0, On::Press, Some("ctrl+f9"), 1, vec![]),
        exit("in up", 1, On::Release, Some("ctrl+f9"), 2, vec![]),
        exit("t", 1, On::Press, Some("t"), 3, record()),
        exit("out", 2, On::Press, Some("ctrl+f9"), 4, vec![]),
        exit("out up", 4, On::Release, Some("ctrl+f9"), 0, vec![]),
        exit("space", 0, On::Press, Some("ctrl+space"), 5, record()),
    ]);
    for up_before in [false, true] {
        let mut run = Run::of(&workflow);
        run.press("ctrl+f9");
        run.press("t");
        if up_before {
            run.release("ctrl+f9");
        }
        let cancelled = run.does(Happening::Cancel);
        assert_eq!(cancelled.let_go, ["t"], "{up_before}");
        if !up_before {
            assert_eq!((run.place.state, run.down()), (1, vec!["ctrl+f9"]));
            assert_eq!(run.press("t").taken, ["t"], "as before");
            run.does(Happening::Cancel);
            assert_eq!(run.release("ctrl+f9").taken, ["in up"]);
        }
        assert_eq!((run.place.state, run.down()), (2, vec![]));
    }
    // Begun by a release: the state it left had the key down.
    let by_release = workflow_of(vec![
        exit("f9", 0, On::Press, Some("f9"), 1, vec![]),
        exit("f9 up", 1, On::Release, Some("f9"), 2, record()),
    ]);
    let mut run = Run::of(&by_release);
    run.press("f9");
    run.release("f9");
    run.does(Happening::Cancel);
    assert_eq!((run.place.state, run.down()), (0, vec![]));
    // A start that lets go of a key first doesn't find it down.
    let mut run = Run::of(&workflow);
    run.press("ctrl+f9");
    run.release("ctrl+f9");
    run.press("ctrl+f9");
    assert_eq!(run.press("ctrl+space").taken, ["out up", "space"]);
    run.does(Happening::Cancel);
    assert_eq!((run.place.state, run.down()), (0, vec![]));
}

#[test]
fn a_key_that_is_down_is_not_pressed_again() {
    let workflow = space();
    let mut run = Run::of(&workflow);
    run.press("space");
    let before = run.place.clone();
    let again = run.press("ctrl+space");
    assert!(again.taken.is_empty() && !again.to_app);
    assert_eq!(run.place, before);
    // Known to be no repeat: during a recording the key counts as held on;
    // else its release was lost and comes first.
    let anew = Happening::PressAnew("space".to_string());
    assert!(run.does(anew.clone()).taken.is_empty());
    assert_eq!(run.place, before);
    run.release("space");
    run.press("space");
    assert_eq!(run.place.state, 4);
    assert_eq!(run.does(anew).taken, ["up", "start"]);
}

#[test]
fn a_key_without_an_exit_is_the_app_s_until_it_goes_up() {
    let mut workflow = space();
    let discard = vec![Step::of(Action::DiscardRecording)];
    let waits = exit("f8 up", 1, On::Release, Some("f8"), 0, discard);
    workflow.exits.push(waits);
    let mut run = Run::of(&workflow);
    assert!(run.press("f8").to_app);
    run.press("space");
    let up = run.release("f8");
    assert!(
        up.taken.is_empty(),
        "the state waits for a release of its own"
    );
    assert_eq!(run.place.state, 1);
}

/// The key that ended a dictation, pressed again: its Shift went up with it,
/// so it isn't the key without, which starts one; also while the last
/// dictation is worked on, of which the evaluator knows nothing.
#[test]
fn a_modifier_from_before_the_last_recording_names_no_start() {
    let stop = vec![Step::of(Action::StopRecording)];
    let starts = |id, from, keys, to| {
        let steps = vec![Step::of(Action::StartRecording)];
        exit(id, from, On::Press, Some(keys), to, steps)
    };
    for circle in [0, 5] {
        let workflow = workflow_of(vec![
            exit("there", 0, On::Press, Some("f9"), 5, vec![]),
            starts("starts", circle, "ctrl+f1", 1),
            starts("holds", circle, "f2", 2),
            exit("up", 2, On::Release, Some("f2"), circle, stop.clone()),
            exit("ends", 1, On::Press, Some("shift+f2"), 3, stop.clone()),
            exit("ended", 3, On::Release, Some("shift+f2"), circle, vec![]),
        ]);
        let mut run = Run::of(&workflow);
        if circle != 0 {
            run.press("f9");
            run.release("f9");
        }
        run.press("ctrl+f1");
        run.release("ctrl+f1");
        assert_eq!(run.press("shift+f2").taken, ["ends"]);
        // Also where another key comes before the end is up.
        let other = run.press("shift+f2");
        assert!(other.taken.is_empty() && !other.to_app, "a repeat");
        run.release("shift+f2");
        for _ in 0..2 {
            let again = run.press("shift+f2");
            assert!(again.taken.is_empty() && again.to_app, "{:?}", again.taken);
            run.release("shift+f2");
        }
        assert_eq!(run.press("f2").taken, ["holds"]);
    }
}

/// A key a recording's state ignores is the app's in front, unless another
/// state takes that very combination from it, one that does something with it
/// or one without a recording that ignores it, rest as well. Whoever has it, no
/// other exit does.
#[test]
fn a_key_a_state_ignores_goes_where_its_combination_belongs() {
    let nothing = |id, at, keys| exit(id, at, On::Press, Some(keys), at, vec![]);
    let start = vec![Step::of(Action::StartRecording)];
    let mut drawn = vec![
        exit("starts", 0, On::Press, Some("ctrl+f1"), 1, start),
        nothing("rest", 0, "ctrl+f4"),
        nothing("records", 1, "ctrl+f2"),
        nothing("both", 1, "ctrl+f3"),
        exit(
            "f2",
            1,
            On::Press,
            Some("f2"),
            3,
            vec![Step::of(Action::StopRecording)],
        ),
        exit("named", 0, On::Press, Some("f9"), 2, vec![]),
        nothing("idle", 2, "ctrl+f3"),
    ];
    for used in [false, true] {
        if used {
            let steps = vec![Step::of(Action::StopRecording)];
            drawn.push(exit("used", 2, On::Press, Some("ctrl+f5"), 0, vec![]));
            drawn.push(exit("ends", 5, On::Press, Some("ctrl+f2"), 0, steps));
        }
        let workflow = workflow_of(drawn.clone());
        let evaluator = Evaluator::of(&workflow);
        for (before, keys, to_app) in [
            (vec![], "ctrl+f4", false),
            (vec!["ctrl+f1"], "ctrl+f2", !used),
            (vec!["ctrl+f1"], "ctrl+f3", false),
            (vec!["f9"], "ctrl+f3", false),
        ] {
            let mut run = Run::of(&workflow);
            before.iter().for_each(|keys| {
                run.press(keys);
            });
            let place = run.place.clone();
            let taken = evaluator.pressed_exit(&place, keys, |_| false);
            assert_eq!(
                taken.is_none(),
                to_app,
                "{before:?} {keys}, {used}: registered"
            );
            let ignored = run.press(keys);
            assert_eq!(ignored.to_app, to_app, "{before:?} {keys}, {used}");
            assert_eq!(
                (run.place.state, &run.place.down),
                (place.state, &place.down)
            );
        }
    }
}

/// ⌃F1 records secretly, and any other key says that it was typed. ⌃F2 starts a
/// recording at rest: pressed meanwhile it does that, and what is registered
/// says so; F3, which does nothing anywhere, goes to the app in front.
#[test]
fn a_key_that_leaves_a_state_as_any_other_does_what_it_does_behind_it() {
    let starts = |action| vec![Step::of(action)];
    let typed = |keys: &str| Step::with_key(Action::PassKey, keys);
    let discards = Step::of(Action::DiscardRecording);
    let typed_up = vec![discards.clone(), typed("ctrl+f1")];
    let other = vec![discards, typed("ctrl+f1"), typed(OTHER_KEY)];
    let secret = starts(Action::StartSecret);
    let starting = starts(Action::StartRecording);
    let workflow = workflow_of(vec![
        exit("secret", 0, On::Press, Some("ctrl+f1"), 1, secret),
        exit("typed", 1, On::Release, Some("ctrl+f1"), 0, typed_up),
        exit("other", 1, On::Press, Some(OTHER_KEY), 0, other),
        exit("starts", 0, On::Press, Some("ctrl+f2"), 2, starting),
        exit("ends", 2, On::Press, Some("ctrl+f2"), 0, ending()),
    ]);
    let evaluator = Evaluator::of(&workflow);
    let mut run = Run::of(&workflow);
    run.press("ctrl+f1");
    let secret = run.place.clone();
    let taken = |keys: &str| {
        let exit = evaluator.pressed_exit(&secret, keys, |_| false);
        exit.map(|exit| exit.id.clone())
    };
    assert_eq!(taken("ctrl+f2").as_deref(), Some("starts"));
    let answer = run.press("ctrl+f2");
    assert_eq!(answer.taken, ["other", "starts"]);
    let actions: Vec<&Action> = answer.acts.iter().map(|act| &act.step.action).collect();
    let done = [
        &Action::DiscardRecording,
        &Action::PassKey,
        &Action::StartRecording,
    ];
    assert_eq!(actions, done);
    assert!(!answer.to_app);
    let down: Vec<&str> = run.place.down.iter().map(|down| &*down.keys).collect();
    assert_eq!((run.place.state, &down[..]), (2, &["ctrl+f2"][..]));

    assert_eq!(taken("f3"), None);
    run.place = secret.clone();
    let answer = run.press("f3");
    assert_eq!(
        (&answer.taken[..], answer.acts.len()),
        (&["other".to_string()][..], 3)
    );
    assert_eq!(run.place.state, 0);
}

/// ⌃F1 records secretly, and any other key leads on to a state where ⌃F2 starts
/// a recording. Let go of, ⌃F1 leads there too, or to rest, or to a state that
/// has no box for ⌃F2. Whoever holds ⌃F1 back tells that release first, so ⌃F2
/// does what it does where that leads, and is registered for it; where it does
/// nothing there, it is any other key.
#[test]
fn a_key_that_leaves_a_secret_recording_does_what_it_does_where_a_tap_leads() {
    for (tapped, does, begins) in [
        (3, &["other", "starts"][..], true),
        (0, &["typed", "at-rest"][..], true),
        (4, &["other"][..], false),
    ] {
        let typed = |keys: &str| Step::with_key(Action::PassKey, keys);
        let up = vec![Step::of(Action::DiscardRecording), typed("ctrl+f1")];
        let other = [&up[..], &[typed(OTHER_KEY)]].concat();
        let secret = vec![Step::of(Action::StartSecret)];
        let start = || vec![Step::of(Action::StartRecording)];
        let workflow = workflow_of(vec![
            exit("secret", 0, On::Press, Some("ctrl+f1"), 1, secret),
            exit("typed", 1, On::Release, Some("ctrl+f1"), tapped, up),
            exit("other", 1, On::Press, Some(OTHER_KEY), 3, other),
            exit("at-rest", 0, On::Press, Some("ctrl+f2"), 2, start()),
            exit("starts", 3, On::Press, Some("ctrl+f2"), 2, start()),
            exit("ends", 2, On::Press, Some("ctrl+f2"), 0, ending()),
            exit("back", 4, On::Press, Some("ctrl+f3"), 0, vec![]),
        ]);
        let mut run = Run::of(&workflow);
        run.press("ctrl+f1");
        let evaluator = Evaluator::of(&workflow);
        let taken = evaluator.pressed_exit(&run.place, "ctrl+f2", |_| false);
        let registered = does.last().filter(|_| begins).copied();
        assert_eq!(taken.map(|exit| exit.id.as_str()), registered);
        assert_eq!(run.press("ctrl+f2").taken, does);
    }
}

/// F1 starts a recording that shows, and any other key ends it: a start key does
/// that too, and nothing else, and it is registered for it.
#[test]
fn a_key_that_ends_a_recording_that_shows_as_any_other_does_only_that() {
    let start = || vec![Step::of(Action::StartRecording)];
    let workflow = workflow_of(vec![
        exit("first", 0, On::Press, Some("ctrl+f1"), 1, start()),
        exit("other", 1, On::Press, Some(OTHER_KEY), 0, ending()),
        exit("second", 0, On::Press, Some("ctrl+f2"), 2, start()),
        exit("ends", 2, On::Press, Some("ctrl+f2"), 0, ending()),
    ]);
    let mut run = Run::of(&workflow);
    run.press("ctrl+f1");
    let evaluator = Evaluator::of(&workflow);
    let taken = evaluator.pressed_exit(&run.place, "ctrl+f2", |_| false);
    assert_eq!(taken.map(|exit| exit.id.as_str()), Some("other"));
    assert_eq!(run.press("ctrl+f2").taken, ["other"]);
    assert_eq!(run.place.state, 0);
}

/// `cut_with`, by either value: ⇥ goes on to the instruction, ⌃F1 holds a
/// recording, F5 starts one and F2 ends it. ⌃⇥ pressed anew is ⇥ by the first,
/// by the second only while ⌃ may still be down from ⌃F1; the same is
/// registered.
#[test]
fn the_instruction_s_key_counts_with_the_modifiers_the_rules_say() {
    use super::super::rules::CutWith::{ModifiersOfAHoldingKey, ModifiersStillDown};
    let start = || vec![Step::of(Action::StartRecording)];
    let cut = vec![
        Step::of(Action::StopRecording),
        Step::of(Action::StartInstruction),
    ];
    let mut drawn = vec![
        exit("holds", 0, On::Press, Some("ctrl+f1"), 1, start()),
        exit("time", 1, On::Time, Some("ctrl+f1"), 2, vec![]),
        exit("up", 2, On::Release, Some("ctrl+f1"), 0, ending()),
        exit("starts", 0, On::Press, Some("f5"), 1, start()),
        exit("cuts", 1, On::Press, Some("tab"), 3, cut),
        exit("ends", 1, On::Press, Some("f2"), 0, ending()),
        exit("sends", 3, On::Press, Some("f2"), 0, ending()),
    ];
    let taken = |drawn: &[Exit], by, before: &str, keys: &str| {
        let workflow = workflow_of(drawn.to_vec());
        let evaluator = Evaluator::of(&workflow).cutting_with(by);
        let press = |keys: &str| Happening::Press(keys.to_string());
        let place = evaluator.step(&Place::rest(), &press(before), 0).place;
        let up = Happening::Release(before.to_string());
        let place = evaluator.step(&place, &up, 10).place;
        let answer = evaluator.step(&place, &press(keys), 20);
        let now = crate::workflow::registration::by_state::KeysNow::at(
            &evaluator,
            &place,
            &[],
            crate::append_text::KeyPlatform::Macos,
        );
        let registered = now.keys().iter().any(|key| key.combo == keys);
        assert_eq!(registered, !answer.to_app, "{by:?}, {before}, {keys}");
        answer.taken.first().cloned().unwrap_or_default()
    };
    for (by, before, keys, exit) in [
        (ModifiersOfAHoldingKey, "f5", "ctrl+tab", "cuts"),
        (ModifiersOfAHoldingKey, "ctrl+f1", "ctrl+tab", "cuts"),
        (ModifiersOfAHoldingKey, "f5", "alt+tab", ""),
        (ModifiersOfAHoldingKey, "f5", "ctrl+f2", ""),
        (ModifiersOfAHoldingKey, "ctrl+f1", "ctrl+f2", ""),
        (ModifiersStillDown, "f5", "ctrl+tab", ""),
        (ModifiersStillDown, "ctrl+f1", "ctrl+tab", "cuts"),
        (ModifiersStillDown, "ctrl+f1", "ctrl+f2", ""),
    ] {
        assert_eq!(
            taken(&drawn, by, before, keys),
            exit,
            "{by:?}, {before}, {keys}"
        );
    }
    let nothing = exit("drawn", 1, On::Press, Some("ctrl+tab"), 0, ending());
    drawn.push(nothing);
    for by in [ModifiersOfAHoldingKey, ModifiersStillDown] {
        assert_eq!(taken(&drawn, by, "f5", "ctrl+tab"), "drawn", "{by:?}");
    }
}

#[test]
fn a_press_takes_its_own_combination_first_then_the_one_without_held_modifiers() {
    let workflow = workflow_of(vec![
        exit(
            "hold",
            0,
            On::Press,
            Some("ctrl+shift+space"),
            1,
            vec![Step::of(Action::StartRecording)],
        ),
        exit(
            "other",
            1,
            On::Press,
            Some(OTHER_KEY),
            1,
            vec![Step::type_text("o")],
        ),
        exit(
            "tab",
            1,
            On::Press,
            Some("tab"),
            1,
            vec![Step::type_text("t")],
        ),
        exit(
            "ctrl tab",
            1,
            On::Press,
            Some("ctrl+tab"),
            1,
            vec![Step::type_text("c")],
        ),
    ]);
    for (keys, taken) in [
        ("tab", "tab"),
        ("ctrl+tab", "ctrl tab"),
        ("shift+tab", "tab"),
        ("ctrl+shift+tab", "ctrl tab"),
        ("alt+tab", "other"),
        ("f8", "other"),
    ] {
        let mut run = Run::of(&workflow);
        run.press("ctrl+shift+space");
        assert_eq!(run.press(keys).taken, [taken], "{keys}");
    }
    // Once the first combination is up, ⇧ was pressed for the new one.
    let mut run = Run::of(&workflow);
    run.press("ctrl+shift+space");
    run.release("ctrl+shift+space");
    for (keys, taken) in [("shift+tab", "other"), ("tab", "tab")] {
        assert_eq!(run.press(keys).taken, [taken], "{keys}");
        run.release(keys);
    }
    // A modifier that is a key of its own is one beside others too.
    let own = workflow_of(vec![
        exit("hold", 0, On::Press, Some("option_right"), 1, vec![]),
        exit("fn", 1, On::Press, Some("fn"), 2, vec![]),
        exit("f3", 1, On::Press, Some("f3"), 0, vec![]),
    ]);
    // Reported with it, a plain key takes its exit all the same, so the state
    // has a way on, as the page is told.
    let mut run = Run::of(&own);
    run.press("option_right");
    assert_eq!(run.press("option_right+f3").taken, ["f3"]);
    assert!(super::super::keys_at::keys_at(&own)
        .iter()
        .all(|at| at.leads_to_rest || at.circle == 2));
    let mut run = Run::of(&own);
    run.press("option_right");
    assert_eq!(run.press("option_right+fn").taken, ["fn"]);
    run.release("option_right+fn");
    assert_eq!(run.down(), ["option_right"], "by the name of its press");
    let mut run = Run::of(&workflow);
    run.press("ctrl+shift+space");
    assert!(run.press("alt").to_app, "a modifier alone is no other key");
}

/// The end key is still down and only its release leads on: another start
/// key counts at once, as if it were up.
#[test]
fn another_start_key_counts_while_the_end_key_is_still_down() {
    let mut workflow = space();
    let record = vec![Step::of(Action::StartRecording)];
    workflow
        .exits
        .push(exit("f9", 0, On::Press, Some("f9"), 5, record));
    let end = exit("f9 up", 5, On::Release, Some("f9"), 0, ending());
    workflow.exits.push(end);
    let mut run = Run::of(&workflow);
    run.press("space");
    run.release("space");
    run.press("space");
    assert_eq!(run.place.state, 4);
    assert!(run.press("f7").to_app, "one rest has no exit for either");
    let start = run.press("f9");
    assert_eq!(start.taken, ["up", "f9"]);
    assert_eq!(run.down(), ["f9"]);
    assert_eq!(start.let_go, ["space"]);
    assert!(run.release("space").taken.is_empty());
    assert_eq!(run.place.state, 5);
}

#[test]
fn a_step_of_a_newer_version_is_not_taken() {
    let mut workflow = space();
    let later = Step::of(Action::Unknown("dance".to_string()));
    workflow.exits[0].steps.push(later);
    let mut run = Run::of(&workflow);
    let answer = run.press("space");
    assert_eq!(answer.refused.as_deref(), Some("start"));
    assert!(answer.acts.is_empty());
    assert_eq!(run.place.state, REST);
}

#[test]
fn a_cancelled_recording_leads_back_to_the_state_it_came_from() {
    let record = || vec![Step::of(Action::StartRecording)];
    let workflow = workflow_of(vec![
        exit("on", 0, On::Press, Some("f9"), 1, vec![]),
        exit("on up", 1, On::Release, Some("f9"), 2, vec![]),
        exit("start", 2, On::Press, Some("space"), 3, record()),
        exit("end", 3, On::Release, Some("space"), 2, ending()),
    ]);
    let mut run = Run::of(&workflow);
    run.press("f9");
    run.release("f9");
    run.press("space");
    let cancelled = run.does(Happening::Cancel);
    assert_eq!(acts(&cancelled), ["discard_recording"]);
    assert_eq!(cancelled.acts[0].exit, None);
    assert!(cancelled.drops_the_work);
    assert_eq!(run.place.state, 2);
    assert_eq!(cancelled.let_go, ["space"]);
    assert_eq!(run.press("space").taken, ["start"]);
    run.does(Happening::Fail);
    assert!(run.does(Happening::Cancel).acts.is_empty());
    assert_eq!(run.place.state, 2, "nothing was recorded");
    run.does(Happening::Reset);
    assert!(run.evaluator.is_rest(&run.place));
}

/// The exits of a state whose key is where their event needs it.
#[test]
fn what_is_possible_goes_by_the_keys_down() {
    let workflow = space();
    let evaluator = Evaluator::of(&workflow);
    let possible = |place: &Place| -> Vec<String> {
        let exits = evaluator.possible(place).into_iter();
        exits.map(|exit| exit.id.clone()).collect()
    };
    let mut place = Place::rest();
    assert_eq!(possible(&place), ["start"]);
    place = evaluator
        .step(&place, &Happening::Press("space".into()), 0)
        .place;
    assert_eq!(possible(&place), ["tapped", "held"]);
    place.down[0].held = true;
    assert_eq!(possible(&place), ["tapped"]);
}

/// An action stands at any event (user, 2026-12-27): a recording started
/// by a release or a hold time, and ended by each.
#[test]
fn an_action_stands_at_any_event() {
    let record = || vec![Step::of(Action::StartRecording)];
    for start in [On::Press, On::Release, On::Time] {
        for end in [On::Press, On::Release, On::Time] {
            let steps = |on: &On, at: &On, steps: Vec<Step>| if on == at { steps } else { vec![] };
            let workflow = workflow_of(vec![
                exit(
                    "p",
                    0,
                    On::Press,
                    Some("a"),
                    1,
                    steps(&start, &On::Press, record()),
                ),
                exit(
                    "t",
                    1,
                    On::Time,
                    Some("a"),
                    2,
                    steps(&start, &On::Time, record()),
                ),
                exit(
                    "r",
                    2,
                    On::Release,
                    Some("a"),
                    3,
                    steps(&start, &On::Release, record()),
                ),
                exit(
                    "p2",
                    3,
                    On::Press,
                    Some("b"),
                    4,
                    steps(&end, &On::Press, ending()),
                ),
                exit(
                    "t2",
                    4,
                    On::Time,
                    Some("b"),
                    5,
                    steps(&end, &On::Time, ending()),
                ),
                exit(
                    "r2",
                    5,
                    On::Release,
                    Some("b"),
                    0,
                    steps(&end, &On::Release, ending()),
                ),
            ]);
            let mut run = Run::of(&workflow);
            let began = [run.press("a"), run.hold("a"), run.release("a")];
            let ended = [run.press("b"), run.hold("b"), run.release("b")];
            let which = |answers: &[Answer; 3], action: &str| {
                let has = |answer: &Answer| acts(answer).contains(&action);
                [On::Press, On::Time, On::Release]
                    .into_iter()
                    .zip(answers)
                    .find_map(|(on, answer)| has(answer).then_some(on))
            };
            assert_eq!(which(&began, "start_recording"), Some(start.clone()));
            assert_eq!(which(&ended, "insert"), Some(end));
            assert!(run.evaluator.is_rest(&run.place));
        }
    }
}
