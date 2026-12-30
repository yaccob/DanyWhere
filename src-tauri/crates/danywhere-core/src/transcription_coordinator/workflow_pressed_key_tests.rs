//! A step presses the key of its exit (`workflow::PRESSED_KEY`; user,
//! 2026-12-29: "die aktuell gedrückte Taste soll man auch anhängen können, ohne
//! zu wissen, welche sie ist, weil dann kann man die Taste leicht ändern"): from
//! the key as the system reports it to the key press that follows the text, on
//! every system with every keyboard library.

use super::workflow_states::{edited, everywhere, exits, factory, known, staying, Desk, SWITCH};
use crate::append_text::{AppendKey, KeyPlatform};
use crate::end_run::{key_of, plan_after};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::edit::Edit;
use crate::workflow::{Action, Step as WorkflowStep, PRESSED_KEY};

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
    let plans = plans.map(|keys| plan_after(&steps, key_of(keys)).expect("a plan"));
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
