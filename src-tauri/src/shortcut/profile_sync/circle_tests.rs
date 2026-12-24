//! The shortcuts registered while the workflow is in another circle without
//! a recording than rest: a pass after each switch.

use super::*;
use crate::shortcut::backend::fake::{CallLog, RecordingBackend};
use danywhere_core::workflow::edit::{Edit, Target as To};
use danywhere_core::workflow::{stored, Action, On, Step, REST};

/// The factory's settings on `platform` with ⌃F9 at rest leading to a circle
/// where `keys` starts a dictation and ⌃F9 leads back; and that circle.
fn with_a_circle(platform: KeyPlatform, keys: &str) -> (AppSettings, u32) {
    with_a_circle_ended_by(platform, keys, keys)
}

/// [`with_a_circle`], where `ends` ends the dictation `keys` started.
fn with_a_circle_ended_by(platform: KeyPlatform, keys: &str, ends: &str) -> (AppSettings, u32) {
    let mut s = danywhere_core::settings::get_default_settings();
    s.keyboard_implementation = KeyboardImplementation::HandyKeys;
    s.default_values = Some(danywhere_core::profiles::ProfileValues::from_settings(&s));
    danywhere_core::profiles::ensure_profiles(&mut s);
    stored::settle(&mut s, platform, None);
    let exits = |s: &AppSettings| {
        let kept = KeptWorkflows::default().of(s, platform, s.keyboard_implementation);
        kept.made.workflow.exits.clone()
    };
    let end = exits(&s)
        .into_iter()
        .find(|exit| {
            let stops = |step: &Step| step.action == Action::StopRecording;
            exit.on == On::Press && exit.to == REST && exit.steps.iter().any(stops)
        })
        .expect("an end");
    let add = |from, keys: &str, to, steps, like| Edit::AddExit {
        from,
        on: On::Press,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps,
        like,
    };
    let begin = vec![Step::of(Action::StartRecording)];
    let edits = vec![
        add(To::Circle(REST), "ctrl+f9", To::New(1), Vec::new(), None),
        add(To::New(1), "ctrl+f9", To::Circle(REST), Vec::new(), None),
        add(To::New(1), keys, To::New(2), begin, None),
        add(To::New(2), ends, To::New(1), end.steps, Some(end.id)),
    ];
    stored::edit_layer(&mut s, "default", &Edit::Several { edits }, platform).unwrap();
    stored::settle(&mut s, platform, None);
    let circle = exits(&s)
        .iter()
        .find(|exit| exit.from == REST && exit.keys.as_deref() == Some("ctrl+f9"))
        .expect("the switch")
        .to;
    (s, circle)
}

/// Switching registers the circle's keys and takes rest's off, leaves the
/// whole app's shortcuts and a key both circles have alone, and keeps the
/// key that is down until it went up.
#[test]
fn a_switch_registers_the_keys_of_the_circle() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let library = KeyboardImplementation::HandyKeys;
        let (s, circle) = with_a_circle(platform, "t");
        let kept = KeptWorkflows::default().of(&s, platform, library);
        let target = |circle: u32, held: &[&str]| {
            let standing = Standing::in_circle(kept.clone(), circle, held);
            Target {
                wanted: desired_following(
                    &s,
                    "default",
                    false,
                    true,
                    platform,
                    kept.clone(),
                    None,
                    &standing,
                ),
                frozen: Vec::new(),
                held: standing.held,
                label: "the active profile".to_string(),
            }
        };
        let log = CallLog::default();
        let backend = RecordingBackend::new(library, &log);
        let mut following = Following::new();
        let mut pass = |target: Target| {
            following.sync(&backend, || target);
            following.registered.clone()
        };
        let keys = |of: &Registered| {
            let mut keys: Vec<String> = of.values().map(|b| b.current_binding.clone()).collect();
            keys.sort();
            keys
        };
        let is_a_dictations = |binding: &&ShortcutBinding| {
            ["start_key:", "hold_key:", "workflow"]
                .iter()
                .any(|kind| binding.id.starts_with(kind))
        };
        let of_the_app = |of: &Registered| {
            let mut ids = of.clone();
            ids.retain(|_, binding| !is_a_dictations(&&*binding));
            ids
        };
        let rest = pass(target(REST, &[]));
        assert!(keys(&rest).contains(&"ctrl+f9".to_string()), "{platform:?}");
        assert!(!of_the_app(&rest).is_empty(), "{platform:?}");
        for held in [&["ctrl+f9"][..], &[]] {
            let there = pass(target(circle, held));
            assert_eq!(of_the_app(&there), of_the_app(&rest), "{platform:?}");
            let mut dictations: Vec<String> = there
                .values()
                .filter(is_a_dictations)
                .map(|binding| binding.current_binding.clone())
                .collect();
            dictations.sort();
            assert_eq!(dictations, ["ctrl+f9", "t"], "{platform:?}, {held:?} down");
        }
        assert_eq!(pass(target(REST, &[])), rest, "{platform:?}: back");
        let switches = log
            .lines()
            .iter()
            .filter(|line| line.contains("workflow_switch:"))
            .count();
        assert_eq!(switches, 1, "{platform:?}: never taken off");
    }
}

/// A letter alone that starts a dictation in a circle doesn't get through
/// while a password field holds the keys: the lock names it while nothing
/// records too, though no recording registers it.
#[test]
fn the_lock_names_a_letter_that_starts_in_a_circle() {
    use danywhere_core::key_lock::KeyLock;
    let (s, circle) = with_a_circle_ended_by(KeyPlatform::Macos, "t", "ctrl+f10");
    let workflows = KeptWorkflows::new();
    let kept = workflows.of(&s, KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let named = |circle: u32| {
        workflows.stand(Standing::in_circle(kept.clone(), circle, &[]));
        // What the fallback was asked for with nothing recording.
        let asked = shadows_in(&s, "default", false, true, &workflows);
        let stopped: Vec<String> = asked
            .into_values()
            .filter(|one| one.current_binding == "t")
            .map(|one| one.id)
            .collect();
        let (wanted, starts, ending) = locked_keys(&s, "default", true, &workflows);
        let lock = KeyLock::of(&wanted, &starts, &ending, &stopped, None);
        assert_eq!(lock.ends, Vec::<String>::new());
        lock.others
    };
    assert_eq!(named(circle), ["t"]);
    assert_eq!(named(REST), Vec::<String>::new(), "no such key at rest");
}
