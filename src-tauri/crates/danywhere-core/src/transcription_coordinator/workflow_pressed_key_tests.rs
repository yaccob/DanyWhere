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
use crate::workflow::edit::Edit;
use crate::workflow::orders::KeptKeys;
use crate::workflow::{Action, On, Step as WorkflowStep, PRESSED_KEY};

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

#[test]
fn where_nothing_is_recorded_the_key_goes_at_once_and_once() {
    at_the_desk(
        || {
            vec![
                sending(exit(TWO, On::Press, "f7", TWO)),
                sending(exit(REST_, On::Press, "ctrl+f7", REST_)),
            ]
        },
        |mut desk, name| {
            for (place, keys) in [("in a state of its own", "f7"), ("at rest", "ctrl+f7")] {
                desk.press(keys);
                desk.until(desk.now + 3_000);
                let now = format!("keys now {:?}", [keys]);
                assert_eq!(with_keys(&mut desk), [now], "{name}: {place}");
                desk.release(keys);
                assert_eq!(with_keys(&mut desk), Vec::<String>::new(), "{name}");
                assert!(!desk.records(), "{name}: {place}");
                desk.tap(SWITCH);
            }
        },
    );
}

/// As the app draws it, which adds nothing: into rest its key would be down
/// there, whatever is drawn at rest for its release. With the state in between
/// that the page names it runs.
#[test]
fn a_press_from_rest_to_rest_runs_only_with_a_state_in_between() {
    const KEYS: &str = "ctrl+f7";
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let press = |to| sending(exit(REST_, On::Press, KEYS, to));
        let release = |from| exit(from, On::Release, KEYS, REST_);
        for (drawn, runs) in [
            (vec![press(REST_)], false),
            (vec![press(REST_), release(REST_)], false),
            (vec![press(TWO), release(TWO)], true),
        ] {
            let settings = factory(platform, library);
            let settings = drawn_on_the_page(&settings, DEFAULT_PROFILE_ID, drawn, platform);
            let mut desk = Desk::new(&settings, platform, library);
            for _ in 0..2 {
                desk.press(KEYS);
                desk.until(desk.now + 3_000);
                let now = runs.then(|| format!("keys now {:?}", [KEYS]));
                assert_eq!(with_keys(&mut desk), Vec::from_iter(now), "{name}");
                desk.release(KEYS);
                assert_eq!(with_keys(&mut desk), Vec::<String>::new(), "{name}");
            }
        }
    });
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
