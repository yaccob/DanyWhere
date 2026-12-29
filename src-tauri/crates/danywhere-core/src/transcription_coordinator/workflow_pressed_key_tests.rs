//! The key that ends a recording is pressed again once its text is in
//! (`workflow::PRESSED_KEY`; user, 2026-12-27: a key "buffert, die Aufnahme
//! beendet und diese Taste dann einfügt"): by the run of the rules, from the
//! key as the system reports it to the key press that follows the text, on
//! every system with every keyboard library.

use super::workflow_any_other_key::{each, heard_as, SPOKEN_MS};
use super::workflow_states::{
    edited, everywhere, exits, factory, known, staying, Desk, Factory, SWITCH, WORK,
};
use super::*;
use crate::append_text::{AppendKey, KeyPlatform};
use crate::end_run::{plan_after, Plan};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::edit::Edit;
use crate::workflow::{Action, Exit, Step as WorkflowStep, OTHER_KEY, PRESSED_KEY, REST};

/// The key that starts a dictation in the state [`SWITCH`] leads to.
const START: &str = "f8";

/// [`staying`] with a box on `end` that ends the dictation, puts its text in
/// and presses the pressed key.
fn pressing(known: &Factory, end: &str) -> Vec<Edit> {
    let mut edits = staying(known, START, end);
    let Some(Edit::AddExit { steps, like, .. }) = edits.last_mut() else {
        unreachable!("its last box ends the dictation")
    };
    *steps = [
        Action::StopRecording,
        Action::Recognize,
        Action::History,
        Action::Insert,
    ]
    .map(WorkflowStep::of)
    .to_vec();
    steps.push(WorkflowStep::with_key(Action::SendKey, PRESSED_KEY));
    *like = None;
    edits
}

fn workflow(platform: KeyPlatform, library: KeyboardImplementation, end: &str) -> AppSettings {
    let settings = factory(platform, library);
    let edits = pressing(&known(&settings, platform), end);
    edited(&settings, DEFAULT_PROFILE_ID, edits, platform)
}

/// The box that presses it.
fn its_box(settings: &AppSettings, platform: KeyPlatform) -> Exit {
    exits(settings, platform)
        .into_iter()
        .find(|exit| exit.steps.iter().any(|step| step.presses_the_pressed_key()))
        .expect("the box")
}

/// What goes in after each recording that ended, by the key it ended with.
fn delivered(desk: &Desk, settings: &AppSettings, platform: KeyPlatform) -> Vec<Plan> {
    let steps = its_box(settings, platform).steps;
    let app = desk.shared.app();
    let ended = app.ended_with.iter();
    ended
        .map(|key| plan_after(&steps, AppendKey::pressed(key)).expect("a plan"))
        .collect()
}

/// The keys `plans` press after their texts.
fn keys(plans: &[Plan]) -> Vec<Vec<AppendKey>> {
    let parts = plans.iter().map(|plan| plan.one_part().expect("one part"));
    parts.map(|part| part.keys.clone()).collect()
}

fn pressed(combination: &str) -> AppendKey {
    AppendKey::pressed(combination).expect("a key DanyWhere can press")
}

fn into_the_state(desk: &mut Desk) {
    desk.tap(SWITCH);
    desk.did();
    desk.reached();
}

#[test]
fn the_key_follows_the_text_once_and_reaches_the_app_in_no_other_way() {
    let played = std::cell::Cell::new(0);
    everywhere(|platform, library, name| {
        for end in ["m", "left", "return", "shift+return", "ctrl+f7"] {
            let name = format!("{name}, {end}");
            let settings = workflow(platform, library, end);
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            into_the_state(&mut desk);
            desk.tap(START);
            assert!(desk.records() || library == KeyboardImplementation::None);
            if !desk.records() || !desk.keys().iter().any(|key| key == end) {
                // Not registered here, as every box on that key.
                continue;
            }
            // Held until long after the text is in, with the text on its way.
            desk.press(end);
            desk.until(desk.now + 3_000);
            desk.finish();
            desk.until(desk.now + 3_000);
            assert!(!desk.records(), "{name}: ended, and nothing begins");
            desk.release(end);
            desk.until(desk.now + 3_000);
            assert!(!desk.records(), "{name}: nor as it goes up");
            assert_eq!(desk.reached(), Vec::<String>::new(), "{name}: held back");
            let plans = delivered(&desk, &settings, platform);
            assert_eq!(keys(&plans), [vec![pressed(end)]], "{name}");
            played.set(played.get() + 1);
        }
    });
    println!("{} dictations", played.get());
    assert!(played.get() >= 5);
}

#[test]
fn two_dictations_fast_one_after_the_other_press_one_key_each() {
    everywhere(|platform, library, name| {
        if library != KeyboardImplementation::HandyKeys {
            return;
        }
        let settings = workflow(platform, library, "shift+return");
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        into_the_state(&mut desk);
        desk.busy = true;
        desk.tap(START);
        desk.tap("shift+return");
        // The second one begins while the first one's text is on its way.
        desk.tap(START);
        desk.finish();
        assert!(desk.records(), "{name}: the second one runs");
        desk.tap("shift+return");
        desk.finish();
        assert!(!desk.records(), "{name}");
        let plans = delivered(&desk, &settings, platform);
        let once = vec![AppendKey::ShiftEnter];
        assert_eq!(keys(&plans), [once.clone(), once], "{name}");
    });
}

#[test]
fn a_cancelled_dictation_presses_nothing() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = workflow(platform, library, "ctrl+f7");
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        into_the_state(&mut desk);
        desk.tap(START);
        desk.escape();
        desk.until(desk.now + 3_000);
        assert!(!desk.records(), "{name}");
        assert_eq!(delivered(&desk, &settings, platform), [], "{name}");
        // Escape pressed only then takes the state's own key nothing.
        desk.tap(START);
        desk.tap("ctrl+f7");
        let plans = delivered(&desk, &settings, platform);
        assert_eq!(keys(&plans), [vec![pressed("ctrl+f7")]], "{name}");
    });
}

/// His example, with the keys the app registers meanwhile (user, 2026-12-27):
/// a recording runs, any other key is pressed; it ends, the text goes in, and
/// then that key once. The press itself never reaches the app in front, held
/// on or not, and once it is up the key types again.
#[test]
fn any_other_key_ends_the_recording_and_follows_its_text_once() {
    let (due, played) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    each(|platform, library, name| {
        let settings = workflow(platform, library, OTHER_KEY);
        let keys_here = ["m", "return", "left", "f5", "shift+m"];
        due.set(due.get() + keys_here.len());
        for key in keys_here {
            let key = &*heard_as(key, platform, library);
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            into_the_state(&mut desk);
            for round in 1..=2 {
                desk.tap(START);
                desk.until(desk.now + SPOKEN_MS);
                assert!(desk.records(), "{name}: {key}, {round}");
                desk.did();
                desk.press(key);
                assert!(!desk.records(), "{name}: {key} ends it");
                desk.comes_again(key);
                desk.finish();
                desk.comes_again(key);
                desk.release(key);
                desk.until(desk.now + 3_000);
                assert!(!desk.records(), "{name}: {key} begins nothing");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{name}: {key}");
                let plans = delivered(&desk, &settings, platform);
                let once_each = vec![vec![pressed(key)]; round];
                assert_eq!(keys(&plans), once_each, "{name}: {key}, {round}");
                assert!(plans
                    .iter()
                    .all(|plan| plan.one_part().is_some_and(|part| part.keys.len() == 1)));
            }
            desk.tap(key);
            assert_eq!(desk.reached(), [key], "{name}: {key} types again");
            played.set(played.get() + 1);
        }
    });
    println!("{} keys", played.get());
    assert_eq!(played.get(), due.get());
    assert!(played.get() >= 5, "none was played");
}

/// A press as it is reported to the run, whatever is registered.
fn reported(desk: &mut Desk, keys: &str, is_pressed: bool) {
    let now = desk.now + 40;
    desk.until(now);
    let received_at = desk.at();
    desk.command(Command::Input(InputEvent {
        binding_id: "reported".to_string(),
        hotkey_string: keys.to_string(),
        is_pressed,
        hold_threshold: Duration::ZERO,
        external: None,
        received_at,
        roles: Roles::default(),
    }));
}

#[test]
fn any_other_key_is_the_one_that_was_pressed() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = workflow(platform, library, OTHER_KEY);
        // macOS reports an arrow and a function key with Fn.
        for key in [
            "m",
            "left",
            "fn+left",
            "fn+f5",
            "return",
            "shift+return",
            "ctrl+shift+f7",
        ] {
            let mut desk = Desk::new(&settings, platform, library).by_rules();
            into_the_state(&mut desk);
            desk.tap(START);
            desk.until(desk.now + SPOKEN_MS);
            assert!(desk.records(), "{name}");
            reported(&mut desk, key, true);
            assert!(!desk.records(), "{name}: {key} ends it");
            reported(&mut desk, key, false);
            desk.finish();
            assert!(!desk.records(), "{name}: {key}");
            let plans = delivered(&desk, &settings, platform);
            assert_eq!(keys(&plans), [vec![pressed(key)]], "{name}: {key}");
        }
        // A modifier alone is no other key.
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        into_the_state(&mut desk);
        desk.tap(START);
        desk.until(desk.now + SPOKEN_MS);
        reported(&mut desk, "shift", true);
        assert!(desk.records(), "{name}: a modifier alone ends nothing");
    });
}

/// Where the box for any other key doesn't press it, the app isn't told
/// which one it was: nothing changes for a workflow without the action.
#[test]
fn without_the_action_nobody_hears_which_key_it_was() {
    everywhere(|platform, library, name| {
        if library == KeyboardImplementation::None {
            return;
        }
        let settings = factory(platform, library);
        let mut edits = pressing(&known(&settings, platform), OTHER_KEY);
        if let Some(Edit::AddExit { steps, .. }) = edits.last_mut() {
            steps.pop();
        }
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library).by_rules();
        into_the_state(&mut desk);
        desk.tap(START);
        desk.until(desk.now + SPOKEN_MS);
        reported(&mut desk, "m", true);
        assert_eq!(desk.shared.app().ended_with, [OTHER_KEY], "{name}");
    });
}

#[test]
fn it_stands_only_after_the_text_and_at_a_key_that_can_be_pressed() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let refused = |change: &dyn Fn(&mut Vec<WorkflowStep>), end: &str| {
            let mut edits = pressing(&known(&settings, platform), end);
            let Some(Edit::AddExit { steps, .. }) = edits.last_mut() else {
                unreachable!()
            };
            change(steps);
            let mut settings = settings.clone();
            let several = Edit::Several { edits };
            crate::workflow::stored::edit_layer(
                &mut settings,
                DEFAULT_PROFILE_ID,
                &several,
                platform,
            )
            .is_err()
        };
        assert!(!refused(&|_| {}, "ctrl+f7"), "{name}");
        assert!(refused(&|steps| steps.swap(3, 4), "ctrl+f7"), "{name}");
        let twice = |steps: &mut Vec<WorkflowStep>| steps.push(steps[4].clone());
        assert!(refused(&twice, "ctrl+f7"), "{name}");
        let clipboard =
            |steps: &mut Vec<WorkflowStep>| steps[3] = WorkflowStep::of(Action::Clipboard);
        assert!(refused(&clipboard, "ctrl+f7"), "{name}");
        assert!(refused(&|_| {}, "ctrl+shift"), "{name}: modifiers alone");
    });
}

/// It is kept as it was stored, in a profile too, and read again it runs.
#[test]
fn a_profile_keeps_it_and_runs_it() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let edits = pressing(&known(&settings, platform), "ctrl+f7");
        let changed = edited(&settings, WORK, edits, platform);
        let work = changed.profiles.iter().find(|one| one.id == WORK).unwrap();
        let stored = work.values.workflow.as_ref().expect("its own workflow");
        assert!(stored.to_string().contains(r#""key":"pressed""#), "{name}");
        let mine = crate::app_profiles::with_values(&changed, Some(&work.values));
        let of_work = its_box(&mine, platform);
        assert_ne!(of_work.from, REST, "{name}");
    });
}
