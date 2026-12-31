//! A step presses the key of its exit (`workflow::PRESSED_KEY`; user,
//! 2026-12-29: "die aktuell gedrückte Taste soll man auch anhängen können, ohne
//! zu wissen, welche sie ist, weil dann kann man die Taste leicht ändern"): from
//! the key as the system reports it to the key press that follows the text, on
//! every system with every keyboard library.

use super::workflow_states::{
    doing, drawn_on_the_page, edited, everywhere, exit, exits, factory, known, staying, Desk,
    REST_, SWITCH, THREE, TWO,
};
use crate::append_text::{AppendKey, KeyPlatform};
use crate::end_run::{key_of, plan_after};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::transcription_coordinator::Command;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::orders::KeptKeys;
use crate::workflow::{Action, On, Step as WorkflowStep, OTHER_KEY, PRESSED_KEY};

/// In the state [`SWITCH`] leads to, `start` begins a dictation and `end` ends
/// it: its text goes in, and the key of that exit follows.
fn pressing(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    start: &str,
    end: &str,
) -> AppSettings {
    let settings = factory(platform, library);
    let mut edits = staying(&known(&settings, platform), start, end);
    let Some(Edit::AddExit { steps, like, .. }) = edits.last_mut() else {
        unreachable!("its last exit ends the dictation")
    };
    let ends = [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ];
    *steps = ends.map(WorkflowStep::of).to_vec();
    steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    *like = None;
    edited(&settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// The keys that follow the text of each dictation that ended at `desk`.
fn followed(desk: &Desk, settings: &AppSettings, platform: KeyPlatform) -> Vec<Vec<AppendKey>> {
    let mut all = exits(settings, platform).into_iter();
    let presses = all.find(|exit| exit.steps.iter().any(WorkflowStep::presses_its_key));
    let steps = presses.expect("the exit that presses its key").steps;
    let app = desk.shared.app();
    let plans = app.ended_with.iter();
    let plans =
        plans.map(|keys| plan_after(&steps, key_of(keys), &KeptKeys::default()).expect("a plan"));
    plans
        .map(|plan| plan.one_part().expect("one part").keys.clone())
        .collect()
}

/// One dictation which `end` ends, down until long after its text is in, and
/// one more tap of `start`.
fn plays(settings: &AppSettings, at: (KeyPlatform, KeyboardImplementation), keys: [&str; 2]) {
    let [start, end] = keys;
    let name = format!("{at:?}, {start} to {end}");
    let mut desk = Desk::new(settings, at.0, at.1);
    desk.tap(SWITCH);
    desk.tap(start);
    assert!(desk.records(), "{name}: begun");
    desk.until(desk.now + 1_000);
    desk.press(end);
    desk.until(desk.now + 3_000);
    desk.finish();
    desk.until(desk.now + 3_000);
    assert!(!desk.records(), "{name}: ended, and nothing begins");
    desk.release(end);
    desk.until(desk.now + 3_000);
    assert!(!desk.records(), "{name}: nor as the key goes up");
    let sent = key_of(end).expect(end);
    assert_eq!(followed(&desk, settings, at.0), [vec![sent]], "{name}");
    desk.tap(start);
    assert!(desk.records(), "{name}: that the key went up was heard");
}

#[test]
fn the_key_of_the_exit_follows_the_text_once_and_begins_nothing() {
    everywhere(|platform, library, _| {
        if library == KeyboardImplementation::None {
            return;
        }
        for keys in [
            ["f8", "space"],
            ["space", "space"],
            ["f8", "return"],
            ["f8", "shift+return"],
        ] {
            let settings = pressing(platform, library, keys[0], keys[1]);
            plays(&settings, (platform, library), keys);
        }
    });
}

/// What the button puts on another key is every exit on the old one.
#[test]
fn moved_to_another_key_the_step_presses_that_one_untouched() {
    everywhere(|platform, library, _| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = pressing(platform, library, "space", "space");
        let on_it = exits(&settings, platform).into_iter();
        let on_it = on_it.filter(|exit| exit.keys.as_deref() == Some("space"));
        let change = Edit::ChangeKey {
            exits: on_it.map(|exit| exit.id).collect(),
            keys: "f9".to_string(),
        };
        let moved = edited(&settings, DEFAULT_PROFILE_ID, vec![change], platform);
        plays(&moved, (platform, library), ["f9", "f9"]);
    });
}

/// A modifier alone is none, so that end doesn't run, nor what leads there.
#[test]
fn an_exit_on_a_key_that_can_t_be_sent_doesn_t_run() {
    let library = KeyboardImplementation::HandyKeys;
    let platform = KeyPlatform::current();
    let settings = pressing(platform, library, "f8", "shift_right");
    let mut desk = Desk::new(&settings, platform, library);
    desk.tap(SWITCH);
    desk.tap("f8");
    assert!(!desk.records());
}

// ---- At every exit -----------------------------------------------------------

/// `edit`, and its exit presses its key.
fn sending(mut edit: Edit) -> Edit {
    if let Edit::AddExit { steps, .. } = &mut edit {
        steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    }
    edit
}

/// A desk in the state [`SWITCH`] leads to, where f8 begins a dictation and
/// ends it, with the exits `also`, on every system with every library.
fn at_the_desk(also: impl Fn() -> Vec<Edit>, check: impl Fn(Desk, &str)) {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let mut edits = staying(&known(&settings, platform), "f8", "f8");
        // One on a key that is taken stands in its place.
        for edit in also() {
            let place = |one: &Edit| match (one, &edit) {
                (
                    Edit::AddExit { from, keys, .. },
                    Edit::AddExit {
                        from: at, keys: on, ..
                    },
                ) => from == at && keys == on,
                _ => false,
            };
            match edits.iter().position(place) {
                Some(at) => edits[at] = edit,
                None => edits.push(edit),
            }
        }
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        desk.did();
        check(desk, name);
    });
}

/// What was done with keys since it was asked last, the end of a recording
/// among it.
fn with_keys(desk: &mut Desk) -> Vec<String> {
    let done = desk.did().into_iter();
    done.filter_map(|did| match did.starts_with("stop_recording") {
        true => Some("stop".to_string()),
        false => did.starts_with("keys").then_some(did),
    })
    .collect()
}

/// The recording goes on, and its text takes them along in their order; the
/// next one has none.
#[test]
fn keys_pressed_during_a_recording_go_in_with_its_text() {
    let also = || {
        ["f7", "space"]
            .map(|keys| sending(exit(THREE, On::Press, keys, THREE)))
            .to_vec()
    };
    at_the_desk(also, |mut desk, name| {
        desk.tap("f8");
        for keys in ["f7", "space"] {
            desk.tap(keys);
            assert!(desk.records(), "{name}: {keys}");
        }
        assert_eq!(with_keys(&mut desk), Vec::<String>::new(), "{name}");
        desk.tap("f8");
        let kept = r#"keys with the text ["f7", "space"]"#;
        assert_eq!(with_keys(&mut desk), [kept, "stop"], "{name}");
        desk.finish();
        desk.tap("f8");
        desk.tap("f8");
        assert_eq!(with_keys(&mut desk), ["stop"], "{name}: the next one");
    });
}

/// What is typed meanwhile is told by those moments (`KeptKeys`).
#[test]
fn an_end_is_told_when_its_exits_were_taken() {
    let also = || vec![sending(exit(THREE, On::Press, "f7", THREE))];
    at_the_desk(also, |mut desk, name| {
        let at = ["f8", "f7", "f8"].map(|keys| {
            let now = desk.now;
            desk.tap(keys);
            std::time::Duration::from_millis(now)
        });
        let kept = desk.shared.app().kept.pop().expect("an end");
        let since = kept.since.expect("its start");
        let key = kept.keys[0].1.map(|key| key - since);
        assert_eq!(key, Some(at[1] - at[0]), "{name}: the key");
        let until = kept.until.map(|until| until - since);
        assert_eq!(until, Some(at[2] - at[0]), "{name}: the end");
    });
}

/// Its text is still on its way then: the end's own key waits for it with
/// the ones before (`end_run::plan_after`).
#[test]
fn an_end_that_inserts_nothing_presses_no_key_before_its_work_is_done() {
    let only_history = [Action::StopRecording, Action::Recognize, Action::History];
    let clipboard = [&only_history[..], &[Action::Clipboard]].concat();
    for steps in [&only_history[..], &clipboard] {
        let also = || {
            vec![
                sending(exit(THREE, On::Press, "f7", THREE)),
                sending(doing(exit(THREE, On::Press, "f8", TWO), steps)),
            ]
        };
        at_the_desk(also, |mut desk, name| {
            for keys in ["f8", "f7", "f8"] {
                desk.tap(keys);
            }
            let kept = r#"keys with the text ["f7"]"#;
            assert_eq!(with_keys(&mut desk), [kept, "stop"], "{name}: {steps:?}");
            assert_eq!(desk.shared.app().ended_with, ["f8"], "{name}: {steps:?}");
        });
    }
}

/// The key whose press stays at rest in the tests from here on, and another.
const STAYS: &str = "ctrl+f7";
const ANOTHER: &str = "ctrl+f8";

/// A desk at rest with nothing but `boxes` drawn beside the factory's workflow,
/// as the app draws them, on every system with every library.
fn at_rest_with(boxes: impl Fn() -> Vec<Edit>, check: impl Fn(Desk, &str)) {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let settings = drawn_on_the_page(&settings, DEFAULT_PROFILE_ID, boxes(), platform);
        check(Desk::new(&settings, platform, library), name);
    });
}

/// `keys` sends its key at rest and stays there.
fn stays(keys: &str) -> Edit {
    sending(exit(REST_, On::Press, keys, REST_))
}

fn sent(keys: &str) -> String {
    format!("keys now {:?}", [keys])
}

#[test]
fn where_nothing_is_recorded_the_key_goes_at_once_and_once() {
    // [`SWITCH`] leads to a state of its own and, once it is up again, back.
    let boxes = || {
        vec![
            exit(REST_, On::Press, SWITCH, TWO),
            exit(TWO, On::Press, SWITCH, THREE),
            exit(THREE, On::Release, SWITCH, REST_),
            sending(exit(TWO, On::Press, "f7", TWO)),
            stays(STAYS),
        ]
    };
    at_rest_with(boxes, |mut desk, name| {
        for (place, keys) in [
            ("at rest", STAYS),
            ("in a state of its own", "f7"),
            ("at rest again", STAYS),
        ] {
            desk.press(keys);
            desk.until(desk.now + 3_000);
            assert_eq!(with_keys(&mut desk), [sent(keys)], "{name}: {place}");
            desk.release(keys);
            assert_eq!(with_keys(&mut desk), Vec::<String>::new(), "{name}");
            assert!(!desk.records(), "{name}: {place}");
            desk.tap(SWITCH);
        }
    });
}

/// Its own key doesn't count as down there, so it needs no state in between, and
/// one that is drawn changes nothing, nor does a box for its release at rest.
#[test]
fn a_press_from_rest_to_rest_sends_its_key_once_each_time() {
    let release = |from| exit(from, On::Release, STAYS, REST_);
    let in_between = || vec![sending(exit(REST_, On::Press, STAYS, TWO)), release(TWO)];
    let drawn: [&dyn Fn() -> Vec<Edit>; 3] = [
        &|| vec![stays(STAYS)],
        &|| vec![stays(STAYS), release(REST_)],
        &in_between,
    ];
    for (nr, boxes) in drawn.into_iter().enumerate() {
        at_rest_with(boxes, |mut desk, name| {
            for time in ["first", "second", "third"] {
                desk.press(STAYS);
                desk.until(desk.now + 3_000);
                assert_eq!(with_keys(&mut desk), [sent(STAYS)], "{name}, {nr}: {time}");
                desk.release(STAYS);
                desk.until(desk.now + 1_000);
                assert_eq!(with_keys(&mut desk), Vec::<String>::new(), "{name}, {nr}");
            }
            assert_eq!(desk.reached(), Vec::<String>::new(), "{name}, {nr}");
        });
    }
}

/// However long it is held and however late the system begins to repeat it, which
/// macOS can be set to do after 1.8 s. The libraries leave repeats out before
/// that; here they come all the same, while no dictation is worked on.
#[test]
fn a_key_held_that_stays_at_rest_is_sent_once() {
    let boxes = || vec![stays(STAYS)];
    for repeats_after in [200, 500, 1_000, 1_800] {
        at_rest_with(boxes, |mut desk, name| {
            let what = format!("{name}, repeated after {repeats_after} ms");
            for time in ["first", "second"] {
                desk.press(STAYS);
                desk.until(desk.now + repeats_after);
                for _ in 0..80 {
                    desk.comes_again(STAYS);
                    desk.until(desk.now + 40);
                }
                assert_eq!(with_keys(&mut desk), [sent(STAYS)], "{what}: {time}");
                desk.release(STAYS);
                desk.until(desk.now + 1_000);
                assert_eq!(with_keys(&mut desk), Vec::<String>::new(), "{what}: {time}");
            }
        });
    }
}

/// Whichever of the two goes up first.
#[test]
fn another_key_is_sent_while_the_first_is_still_down() {
    let release = || exit(REST_, On::Release, STAYS, REST_);
    for released in [false, true] {
        let boxes = || {
            let more = released.then(release);
            [stays(STAYS), stays(ANOTHER)]
                .into_iter()
                .chain(more)
                .collect()
        };
        at_rest_with(boxes, |mut desk, name| {
            for up in [[STAYS, ANOTHER], [ANOTHER, STAYS]] {
                desk.press(STAYS);
                desk.press(ANOTHER);
                desk.until(desk.now + 1_000);
                let both = [sent(STAYS), sent(ANOTHER)];
                assert_eq!(with_keys(&mut desk), both, "{name}, {up:?} go up");
                desk.release(up[0]);
                // The one that went up is pressed again beside the other.
                desk.tap(up[0]);
                desk.release(up[1]);
                desk.until(desk.now + 1_000);
                assert_eq!(with_keys(&mut desk), [sent(up[0])], "{name}, {up:?} go up");
            }
        });
    }
}

/// A dictation begins and ends while the key is still down, and it goes up in
/// the middle or after it.
#[test]
fn a_dictation_goes_on_beside_a_key_that_stays_at_rest() {
    for goes_up_during in [true, false] {
        let boxes = || {
            let start = exit(REST_, On::Press, ANOTHER, TWO);
            vec![
                stays(STAYS),
                doing(start, &[Action::StartRecording]),
                doing(
                    exit(TWO, On::Release, ANOTHER, REST_),
                    &[
                        Action::StopRecording,
                        Action::Recognize,
                        Action::History,
                        Action::Insert,
                    ],
                ),
            ]
        };
        at_rest_with(boxes, |mut desk, name| {
            let what = format!("{name}, up during it: {goes_up_during}");
            desk.press(STAYS);
            desk.press(ANOTHER);
            assert!(desk.records(), "{what}");
            desk.until(desk.now + 1_000);
            if goes_up_during {
                desk.release(STAYS);
                assert!(desk.records(), "{what}");
            }
            desk.release(ANOTHER);
            assert!(!desk.records(), "{what}");
            desk.finish();
            if !goes_up_during {
                desk.release(STAYS);
            }
            desk.until(desk.now + 1_000);
            assert_eq!(
                with_keys(&mut desk),
                [sent(STAYS), "stop".to_string()],
                "{what}"
            );
            desk.tap(STAYS);
            assert_eq!(with_keys(&mut desk), [sent(STAYS)], "{what}: at rest again");
        });
    }
}

/// Nothing would end what it records, so it doesn't run and its key belongs to
/// the app in front.
#[test]
fn a_press_from_rest_to_rest_that_records_begins_nothing() {
    let records = || {
        doing(
            exit(REST_, On::Press, STAYS, REST_),
            &[Action::StartRecording],
        )
    };
    at_rest_with(
        || vec![records()],
        |mut desk, name| {
            desk.press(STAYS);
            desk.until(desk.now + 3_000);
            assert!(!desk.records(), "{name}");
            desk.release(STAYS);
            desk.until(desk.now + 1_000);
            assert!(!desk.records(), "{name}");
            assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
            assert_eq!(desk.reached(), [STAYS], "{name}");
        },
    );
}

/// F9 isn't down at rest, so what is drawn there for its release or its hold time
/// never comes: a recording it began would run on with nothing to end it.
#[test]
fn what_waits_at_rest_for_a_key_that_stays_there_begins_nothing() {
    for on in [On::Release, On::Time] {
        let boxes = || {
            let waits = exit(REST_, on.clone(), STAYS, TWO);
            vec![stays(STAYS), doing(waits, &[Action::StartRecording])]
        };
        at_rest_with(boxes, |mut desk, name| {
            desk.press(STAYS);
            desk.until(desk.now + 3_000);
            desk.release(STAYS);
            desk.until(desk.now + 1_000);
            assert!(!desk.records(), "{name}, {on:?}");
            assert_eq!(desk.did(), [sent(STAYS)], "{name}, {on:?}");
        });
    }
}

/// It begins right at the press, and only its text brings the key.
#[test]
fn the_key_that_begins_a_recording_goes_in_with_its_text() {
    let also = || {
        let start = exit(TWO, On::Press, "f8", THREE);
        vec![sending(doing(start, &[Action::StartRecording]))]
    };
    at_the_desk(also, |mut desk, name| {
        desk.press("f8");
        assert_eq!(desk.did(), ["start_recording"], "{name}");
        desk.release("f8");
        desk.tap("f8");
        let kept = r#"keys with the text ["f8"]"#;
        assert_eq!(with_keys(&mut desk), [kept, "stop"], "{name}");
    });
}

#[test]
fn a_recording_that_is_cancelled_takes_its_keys_with_it() {
    let also = || vec![sending(exit(THREE, On::Press, "f7", THREE))];
    at_the_desk(also, |mut desk, name| {
        desk.tap("f8");
        desk.tap("f7");
        desk.escape();
        assert!(!desk.records(), "{name}");
        desk.until(desk.now + 3_000);
        if desk.circle() == 0 {
            desk.tap(SWITCH);
        }
        desk.tap("f8");
        desk.tap("f8");
        assert_eq!(with_keys(&mut desk), ["stop"], "{name}");
    });
}

/// Nothing in the workflow began that recording, but one of its exits ends it.
#[test]
fn the_key_that_ends_a_recording_a_service_began_is_named_too() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = pressing(platform, library, "f8", "space");
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(SWITCH);
        desk.command(Command::StartLocked {
            binding_id: "start_key:start".to_string(),
        });
        assert!(desk.records(), "{name}");
        desk.tap("space");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.shared.app().ended_with, ["space"], "{name}");
    });
}

// ---- Two combinations on one key ---------------------------------------------

/// Drawn box by box, each key with its release: F8 begins a dictation in the
/// state [`SWITCH`] leads to. During it ↩ and ⇧↩ lead to one state, which has a
/// release for each of `releases`, in their order: its text goes in, and the key
/// of that exit follows.
fn releasing(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    releases: &[&str],
) -> AppSettings {
    let [on, begins, down, off] = [3, 4, 5, 6].map(Target::New);
    let mut edits = vec![
        exit(REST_, On::Press, SWITCH, on),
        exit(on, On::Release, SWITCH, TWO),
        exit(TWO, On::Press, SWITCH, off),
        exit(off, On::Release, SWITCH, REST_),
        doing(
            exit(TWO, On::Press, "f8", begins),
            &[Action::StartRecording],
        ),
        exit(begins, On::Release, "f8", THREE),
        exit(THREE, On::Press, "return", down),
        exit(THREE, On::Press, "shift+return", down),
    ];
    let ends = [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ];
    edits.extend(releases.iter().map(|keys| {
        let up = exit(down, On::Release, keys, TWO);
        sending(doing(up, &ends))
    }));
    let settings = factory(platform, library);
    drawn_on_the_page(&settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// What follows the text of a dictation during which each of `keys` goes down
/// in this order and then up, the last one first: the second one is the same key
/// held on, with ⇧ gone or added.
fn let_go_of(
    at: (KeyPlatform, KeyboardImplementation),
    releases: &[&str],
    keys: &[&str],
) -> Vec<Vec<AppendKey>> {
    let settings = releasing(at.0, at.1, releases);
    let mut desk = Desk::new(&settings, at.0, at.1);
    desk.may_be_taken_off = true;
    desk.tap(SWITCH);
    desk.tap("f8");
    assert!(desk.records(), "{at:?}: begun");
    desk.until(desk.now + 1_000);
    for key in keys {
        desk.press(key);
        assert!(desk.records(), "{at:?}, {keys:?}: goes on while it is down");
    }
    for key in keys.iter().rev() {
        desk.release(key);
    }
    desk.until(desk.now + 3_000);
    assert!(!desk.records(), "{at:?}, {keys:?}: ended");
    desk.finish();
    followed(&desk, &settings, at.0)
}

/// A key that goes with the text may send a message, so it is the one that was
/// pressed.
#[test]
fn of_two_combinations_on_one_key_the_one_that_was_pressed_follows_the_text() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let at = (platform, library);
        for releases in [["return", "shift+return"], ["shift+return", "return"]] {
            for keys in [
                &["return"][..],
                &["shift+return"],
                // ⇧ goes up first, and the system repeats the key without it.
                &["shift+return", "return"],
                // ⇧ comes only once the key is down.
                &["return", "shift+return"],
            ] {
                let pressed = key_of(keys[0]).expect(keys[0]);
                let follows = let_go_of(at, &releases, keys);
                assert_eq!(
                    follows,
                    [vec![pressed]],
                    "{name}, {releases:?}: {keys:?} down"
                );
            }
        }
    });
}

/// One release drawn for either combination: the key follows as it was pressed,
/// not as the release is drawn.
#[test]
fn a_key_let_go_of_follows_the_text_as_it_was_pressed() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        for drawn in ["return", "shift+return"] {
            for keys in ["shift+return", "return"] {
                let pressed = key_of(keys).expect(keys);
                let follows = let_go_of((platform, library), &[drawn], &[keys]);
                assert_eq!(follows, [vec![pressed]], "{name}, {drawn} up: {keys} down");
            }
        }
    });
}

/// The same where the recording goes on: it goes in with its text.
#[test]
fn a_key_let_go_of_during_a_recording_goes_in_as_it_was_pressed() {
    let down = Target::New(3);
    let also = || {
        vec![
            exit(THREE, On::Press, "shift+return", down),
            sending(exit(down, On::Release, "return", THREE)),
        ]
    };
    at_the_desk(also, |mut desk, name| {
        desk.tap("f8");
        if desk.hears("shift+return").is_none() {
            // Taken there only where the press sends a key or its release ends
            // the recording (`registration::pressed_to_end`).
            assert!(name.starts_with("linux"), "{name}");
            return;
        }
        desk.tap("shift+return");
        assert!(desk.records(), "{name}");
        desk.tap("f8");
        let kept = r#"keys with the text ["shift+return"]"#;
        assert_eq!(with_keys(&mut desk), [kept, "stop"], "{name}");
    });
}

// ---- At any other key --------------------------------------------------------

/// A key that holds a recording, held back from the app in front where the
/// system can: on macOS, by handy-keys.
const HOLD: &str = "alt+space";

/// Any other key does `steps`, and presses itself where `sends`.
fn on_any_other(from: Target, to: Target, steps: &[WorkflowStep], sends: bool) -> Edit {
    let mut other = exit(from, On::Press, OTHER_KEY, to);
    if let Edit::AddExit { steps: does, .. } = &mut other {
        *does = steps.to_vec();
    }
    match sends {
        true => sending(other),
        false => other,
    }
}

const ENDS: [Action; 4] = [
    Action::StopRecording,
    Action::Recognize,
    Action::History,
    Action::Insert,
];

/// No shortcut takes such a key, so it reaches the app in front by itself, and
/// what holds the first one back only says that this one was a tap.
#[test]
fn a_key_that_makes_the_one_held_back_a_tap_arrives_once() {
    let at = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let handed_on = [HOLD, OTHER_KEY].map(|key| WorkflowStep::with_key(Action::PassKey, key));
    let drops = [WorkflowStep::of(Action::DiscardRecording)];
    for (passes, sends) in [(false, false), (false, true), (true, false), (true, true)] {
        let steps = match passes {
            true => [&drops[..], &handed_on].concat(),
            false => drops.to_vec(),
        };
        let boxes = vec![
            doing(exit(REST_, On::Press, HOLD, TWO), &[Action::StartSecret]),
            doing(exit(TWO, On::Time, HOLD, THREE), &[Action::RevealRecording]),
            doing(
                exit(TWO, On::Release, HOLD, REST_),
                &[Action::DiscardRecording],
            ),
            on_any_other(TWO, REST_, &steps, sends),
            doing(exit(THREE, On::Release, HOLD, REST_), &ENDS),
        ];
        let settings = drawn_on_the_page(&factory(at.0, at.1), DEFAULT_PROFILE_ID, boxes, at.0);
        let mut desk = Desk::new(&settings, at.0, at.1);
        for keys in ["g", "shift+g", "ctrl+f8", "return"] {
            let what = format!("{keys}, handed on: {passes}, pressed: {sends}");
            desk.press(HOLD);
            assert_eq!(desk.did(), ["start_secret"], "{what}");
            desk.press(keys);
            desk.release(HOLD);
            desk.release(keys);
            desk.until(desk.now + 3_000);
            assert_eq!(desk.did(), ["discard_recording"], "{what}");
            assert_eq!(desk.reached(), [HOLD, keys], "{what}");
        }
        // Held, it records as ever.
        desk.press(HOLD);
        desk.until(desk.now + 1_000);
        assert_eq!(desk.did(), ["start_secret", "reveal_recording"]);
        desk.release(HOLD);
        assert_eq!(with_keys(&mut desk), ["stop"]);
    }
}

/// While a key holds a recording the shortcuts of rest stay registered, so the
/// app in front gets none of them unless the workflow presses it.
#[test]
fn another_shortcut_pressed_at_any_other_key_goes_in_with_the_text_once() {
    const FN: &str = "ctrl+fn+f5";
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let fn_is_heard =
            library == KeyboardImplementation::HandyKeys && platform != KeyPlatform::Windows;
        for sends in [false, true] {
            let boxes = vec![
                doing(exit(REST_, On::Press, HOLD, TWO), &[Action::StartRecording]),
                on_any_other(TWO, TWO, &[], sends),
                doing(exit(TWO, On::Release, HOLD, REST_), &ENDS),
                stays(STAYS),
                stays("ctrl+shift+f7"),
                // Not on every system a key that can be sent.
                doing(exit(REST_, On::Press, FN, THREE), &[Action::StartRecording]),
                doing(exit(THREE, On::Release, FN, REST_), &ENDS),
            ];
            let settings = factory(platform, library);
            let settings = drawn_on_the_page(&settings, DEFAULT_PROFILE_ID, boxes, platform);
            for keys in ["g", "shift+g", STAYS, "ctrl+shift+f7", FN] {
                let what = format!("{name}, {keys}, pressed: {sends}");
                let mut desk = Desk::new(&settings, platform, library);
                desk.press(HOLD);
                desk.until(desk.now + 1_000);
                let is_taken = desk.hears(keys).is_some();
                assert_eq!(
                    is_taken,
                    keys.contains("ctrl") && (keys != FN || fn_is_heard),
                    "{what}"
                );
                desk.tap(keys);
                assert_eq!(desk.reached().is_empty(), is_taken, "{what}");
                desk.release(HOLD);
                // One nobody can send here doesn't keep the text from going in.
                let kept = (sends && is_taken && key_of(keys).is_some())
                    .then(|| format!("keys with the text {:?}", [keys]));
                let did: Vec<String> = kept.into_iter().chain(["stop".to_string()]).collect();
                assert_eq!(with_keys(&mut desk), did, "{what}");
            }
        }
    });
}

/// A shortcut that has an exit of its own where any other key leads does what
/// it does there, and nothing presses it besides.
#[test]
fn a_shortcut_with_an_exit_where_any_other_key_leads_is_not_pressed_besides() {
    const STARTS: &str = "ctrl+f9";
    let at = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let handed_on = [HOLD, OTHER_KEY].map(|key| WorkflowStep::with_key(Action::PassKey, key));
    let steps = [
        &[WorkflowStep::of(Action::DiscardRecording)],
        &handed_on[..],
    ]
    .concat();
    for sends in [false, true] {
        let boxes = vec![
            doing(exit(REST_, On::Press, HOLD, TWO), &[Action::StartSecret]),
            doing(exit(TWO, On::Time, HOLD, THREE), &[Action::RevealRecording]),
            doing(
                exit(TWO, On::Release, HOLD, REST_),
                &[Action::DiscardRecording],
            ),
            on_any_other(TWO, REST_, &steps, sends),
            doing(exit(THREE, On::Release, HOLD, REST_), &ENDS),
            stays(STAYS),
            doing(
                exit(REST_, On::Press, STARTS, THREE),
                &[Action::StartRecording],
            ),
            doing(exit(THREE, On::Release, STARTS, REST_), &ENDS),
        ];
        let settings = drawn_on_the_page(&factory(at.0, at.1), DEFAULT_PROFILE_ID, boxes, at.0);
        let pressed_there = sent(STAYS);
        for (keys, does) in [(STAYS, pressed_there.as_str()), (STARTS, "start_recording")] {
            let what = format!("{keys}, pressed: {sends}");
            let mut desk = Desk::new(&settings, at.0, at.1);
            desk.press(HOLD);
            assert_eq!(desk.did(), ["start_secret"], "{what}");
            desk.press(keys);
            assert_eq!(desk.did(), ["discard_recording", does], "{what}");
            assert_eq!(desk.reached(), [HOLD], "{what}");
        }
    }
}
