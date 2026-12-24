//! The shortcuts registered while the workflow is in another circle without
//! a recording than rest: a pass after each switch.

use super::*;
use crate::shortcut::backend::fake::{CallLog, RecordingBackend};
use danywhere_core::settings::{get_default_settings_for, SystemFacts};
use danywhere_core::workflow::edit::{Edit, Target as To};
use danywhere_core::workflow::{stored, Action, On, Step, REST};

/// The factory's settings on `platform` with ⌃F9 at rest leading to a circle
/// where `keys` starts a dictation and ⌃F9 leads back; and that circle.
fn with_a_circle(platform: KeyPlatform, keys: &str) -> (AppSettings, u32) {
    with_a_circle_ended_by(platform, keys, keys)
}

/// [`with_a_circle`], where `ends` ends the dictation `keys` started.
fn with_a_circle_ended_by(platform: KeyPlatform, keys: &str, ends: &str) -> (AppSettings, u32) {
    let (s, circles) = with_circles(platform, &[(keys, ends)]);
    (s, circles[0])
}

/// The factory's settings on `platform` with ⌃F9, ⌃F10 and so on at rest
/// leading to a circle each, and back; there the first key of each of
/// `dictations` starts a dictation, which its second one ends. And those
/// circles.
fn with_circles(platform: KeyPlatform, dictations: &[(&str, &str)]) -> (AppSettings, Vec<u32>) {
    let mut s = get_default_settings_for(&SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    });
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
    let switch = |at: usize| format!("ctrl+f{}", 9 + at);
    let mut edits = Vec::new();
    for (at, (keys, ends)) in dictations.iter().enumerate() {
        let number = u32::try_from(2 * at).unwrap();
        let (idle, recording) = (To::New(number + 1), To::New(number + 2));
        let like = Some(end.id.clone());
        edits.extend([
            add(To::Circle(REST), &switch(at), idle, Vec::new(), None),
            add(idle, &switch(at), To::Circle(REST), Vec::new(), None),
            add(idle, keys, recording, begin.clone(), None),
            add(recording, ends, idle, end.steps.clone(), like),
        ]);
    }
    stored::edit_layer(&mut s, "default", &Edit::Several { edits }, platform).unwrap();
    stored::settle(&mut s, platform, None);
    let exits = exits(&s);
    let leads_to = |at: usize| {
        let there = |keys: Option<&str>| keys == Some(switch(at).as_str());
        let mut from_rest = exits.iter().filter(|exit| exit.from == REST);
        let found = from_rest.find(|exit| there(exit.keys.as_deref()));
        found.expect("the switch").to
    };
    let circles = (0..dictations.len()).map(leads_to).collect();
    (s, circles)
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

/// The keys a password field keeps, and what the lock names of them, in `circle` with a recording begun there running or not:
/// what the fallback is asked for, and the names of the ends and of the
/// others.
fn kept_by_a_password_field(
    s: &AppSettings,
    workflows: &KeptWorkflows,
    circle: u32,
    recording: bool,
) -> [Vec<String>; 3] {
    use danywhere_core::key_combo::rules::heard_under_secure_input;
    use danywhere_core::key_lock::KeyLock;
    let kept = workflows.of(s, KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    assert!(kept.runs);
    workflows.stand(Standing::in_circle(kept.clone(), circle, &[]));
    workflows.follow(recording.then(|| danywhere_core::workflow::Followed {
        layer: "default".to_string(),
        kept,
    }));
    let mut asked = shadows_in(s, "default", recording, true, workflows);
    asked.retain(|_, one| !heard_under_secure_input(&one.current_binding));
    // The factory's hold shortcut without a modifier, on every path.
    asked.retain(|id, _| !id.starts_with("hold_key:"));
    let stopped: Vec<String> = asked.keys().cloned().collect();
    let (wanted, starts, ending) = locked_keys(s, "default", true, workflows);
    let lock = KeyLock::of(&wanted, &starts, &ending, &stopped, None);
    assert!(lock
        .end_with
        .is_some_and(|keys| heard_under_secure_input(&keys)));
    assert_eq!(lock.holds, Vec::<String>::new());
    let sorted = |mut keys: Vec<String>| {
        keys.sort();
        keys
    };
    let asked = asked.into_values().map(|one| one.current_binding).collect();
    [sorted(asked), sorted(lock.ends), sorted(lock.others)]
}

/// A letter that ends only the dictations begun in its circle is a stopped
/// end there, not in a dictation begun at rest, which it never ends.
#[test]
fn a_letter_that_ends_another_circles_dictation_is_not_told() {
    let (s, circle) = with_a_circle(KeyPlatform::Macos, "t");
    let workflows = KeptWorkflows::new();
    let none = Vec::<String>::new;
    let told = |circle: u32| kept_by_a_password_field(&s, &workflows, circle, true);
    assert_eq!(
        told(circle),
        [vec!["t".to_string()], vec!["t".to_string()], none()]
    );
    assert_eq!(told(REST), [none(), none(), none()]);
}

/// Workflows with up to three circles at random, and random ways through
/// them: the fallback is asked for a key that types a character, and the
/// lock names it, exactly where it starts or ends a dictation now.
#[test]
fn only_the_letters_that_mean_something_now_are_told() {
    /// A combination, and whether it types a character.
    type Key = (&'static str, bool);
    const KEYS: [Key; 21] = [
        ("t", true),
        ("shift+z", true),
        ("shift_left+e", true),
        ("7", true),
        ("-", true),
        ("section", true),
        ("keypad1", true),
        ("shift+keypad1", true),
        ("tab", false),
        ("f7", false),
        ("shift+f7", false),
        ("left", false),
        ("keypadenter", false),
        ("option+t", true),
        ("option_right+shift+e", true),
        ("option+keypad1", true),
        ("option+tab", false),
        ("option+f7", false),
        ("ctrl+t", false),
        ("ctrl+option+j", false),
        ("cmd+shift+7", false),
    ];
    let mut seed = 672_u64;
    let mut any = |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap() % below
    };
    for round in 0..150 {
        let dictations: Vec<(Key, Key)> = (0..=any(3))
            .map(|_| {
                let starts = KEYS[any(KEYS.len())];
                let toggles = any(3) == 0;
                (
                    starts,
                    if toggles {
                        starts
                    } else {
                        KEYS[any(KEYS.len())]
                    },
                )
            })
            .collect();
        let keys: Vec<(&str, &str)> = dictations.iter().map(|(a, b)| (a.0, b.0)).collect();
        let (s, circles) = with_circles(KeyPlatform::Macos, &keys);
        let workflows = KeptWorkflows::new();
        for _ in 0..8 {
            let (at, recording) = (any(circles.len() + 1), any(2) == 0);
            let circle = circles.get(at).copied().unwrap_or(REST);
            let means = dictations
                .get(at)
                .map(|(start, end)| if recording { end } else { start });
            let silent = means
                .filter(|(_, types)| *types)
                .map(|(keys, _)| keys.to_string());
            let expected: Vec<String> = silent.into_iter().collect();
            let [asked, ends, others] = kept_by_a_password_field(&s, &workflows, circle, recording);
            let told = format!("{round}: {keys:?}, circle {at}, recording {recording}");
            assert_eq!(asked, expected, "{told}");
            assert_eq!([ends.clone(), others].concat(), expected, "{told}");
            assert!(!recording || ends == expected, "{told}");
            if let Some((keys, false)) = means {
                let wanted = shadows_in(&s, "default", recording, true, &workflows);
                assert!(
                    wanted.values().any(|one| one.current_binding == *keys),
                    "{told}"
                );
            }
        }
    }
}
