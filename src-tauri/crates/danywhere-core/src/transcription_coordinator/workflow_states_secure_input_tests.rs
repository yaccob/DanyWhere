//! While another app holds the keys (Secure Input on macOS), a workflow's keys
//! come through the system's shortcuts, also those named with their side.

use super::*;

/// Another app holds the keys: the circle, its keys and the way back work
/// through the system's shortcuts too.
#[test]
fn a_circle_works_while_another_app_holds_the_keys() {
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = staying(&known, "ctrl+f8", "ctrl+f7");
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    let mut desk = Desk::locked(&settings);
    desk.tap(SWITCH);
    let two = desk.circle();
    assert_ne!(two, REST);
    assert_eq!(desk.keys(), ["ctrl+f8", SWITCH]);
    for _ in 0..2 {
        desk.tap("ctrl+f8");
        desk.tap("ctrl+f7");
        let stop = stopped(&known, &settings, platform);
        assert_eq!(desk.did(), [STARTS.to_string(), stop]);
        assert_eq!(desk.circle(), two);
    }
    desk.tap(SWITCH);
    assert_eq!(desk.circle(), REST);
}

/// The same with a key named with its side, which the system's shortcuts
/// report without: down while the shortcuts change, it stays until it goes
/// up, and it leads there and back.
#[test]
fn a_key_with_its_side_switches_while_another_app_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    const LEFT: &str = "ctrl_left+f9";
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = vec![
        exit(REST_, On::Press, LEFT, TWO),
        exit(TWO, On::Press, "ctrl_right+f8", REST_),
        doing(exit(TWO, On::Press, LEFT, THREE), &[Action::StartRecording]),
        ending(THREE, "ctrl_left+f7", TWO, &known.end),
    ];
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    for mut desk in [
        Desk::locked(&settings),
        Desk::new(&settings, platform, library),
    ] {
        let as_registered = |desk: &Desk, keys: &str| desk.shared.app().comes_as(keys);
        desk.press(LEFT);
        let mut both = [LEFT, "ctrl_right+f8"].map(|keys| as_registered(&desk, keys));
        both.sort();
        assert_eq!(desk.keys(), both);
        desk.release(LEFT);
        let two = desk.circle();
        assert_ne!(two, REST);
        for _ in 0..2 {
            desk.tap(LEFT);
            assert!(desk.records());
            desk.tap("ctrl_left+f7");
            assert!(!desk.records());
            assert_eq!(desk.circle(), two);
        }
        assert_eq!(desk.did().len(), 4);
        // No box at rest waits for this one: it stays until it is up.
        let back = as_registered(&desk, "ctrl_right+f8");
        desk.press("ctrl_right+f8");
        assert_eq!(desk.circle(), REST);
        assert!(desk.keys().contains(&back));
        desk.release("ctrl_right+f8");
        assert!(!desk.keys().contains(&back));
    }
}

/// A key drawn for either side in one circle and for one side in another:
/// for the system's shortcuts it is one key, and each tap leads on once.
#[test]
fn a_key_of_either_side_and_of_one_side_is_one_key_while_another_app_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let names = ["ctrl+f9", "ctrl_left+f9", "ctrl_right+f9"];
    let settings = factory(platform, library);
    for first in names {
        for second in names {
            for third in names {
                let edits = vec![
                    exit(REST_, On::Press, first, TWO),
                    exit(TWO, On::Press, second, THREE),
                    exit(THREE, On::Press, third, REST_),
                ];
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let what = format!("{first}, {second}, {third}");
                let mut desk = Desk::locked(&settings);
                let mut been = Vec::new();
                for _ in 0..6 {
                    desk.tap("ctrl_left+f9");
                    been.push(desk.circle());
                }
                assert_eq!(been[2], REST, "{what}: {been:?}");
                assert_eq!(been[..3], been[3..], "{what}");
                assert!(been[0] != REST && been[1] != REST, "{what}: {been:?}");
                assert_ne!(been[0], been[1], "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
    // The same with a recording between two taps.
    let known = known(&settings, platform);
    for first in names {
        for second in names {
            for third in names {
                let edits = vec![
                    exit(REST_, On::Press, first, TWO),
                    doing(
                        exit(TWO, On::Press, second, THREE),
                        &[Action::StartRecording],
                    ),
                    ending(THREE, third, TWO, &known.end),
                    exit(TWO, On::Press, "ctrl+f6", REST_),
                ];
                let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
                let what = format!("{first}, {second}, recording, {third}");
                let mut desk = Desk::locked(&settings);
                desk.tap("ctrl_left+f9");
                let two = desk.circle();
                assert_ne!(two, REST, "{what}");
                for round in 0..2 {
                    desk.tap("ctrl_left+f9");
                    assert!(desk.records(), "{what}, {round}");
                    desk.tap("ctrl_left+f9");
                    assert!(!desk.records(), "{what}, {round}");
                    assert_eq!(desk.circle(), two, "{what}, {round}");
                }
                assert_eq!(desk.did().len(), 4, "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
}

/// Named with a side or without, at its press as at its release, a key begins
/// a dictation and one ends it, also while another app holds the keys: whoever
/// presses them has no other way out of that recording.
#[test]
fn a_dictation_ends_by_a_key_with_its_side_whoever_holds_the_keys() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    if crate::settings::system_platform() == KeyPlatform::Linux {
        return;
    }
    let factory = factory(platform, library);
    let known = known(&factory, platform);
    let sides = ["ctrl", "ctrl_left", "ctrl_right"];
    let last = Target::New(3);
    for (at, start) in sides.into_iter().enumerate() {
        for end in sides {
            let up = sides[(at + 1) % sides.len()];
            let (down, ends) = (format!("{start}+f9"), format!("{end}+f8"));
            let edits = vec![
                doing(
                    exit(REST_, On::Press, &down, TWO),
                    &[Action::StartRecording],
                ),
                exit(TWO, On::Release, &format!("{up}+f9"), THREE),
                ending(THREE, &ends, last, &known.end),
                exit(last, On::Release, &format!("{up}+f8"), REST_),
            ];
            let settings = drawn_on_the_page(&factory, DEFAULT_PROFILE_ID, edits, platform);
            for (is, mut desk) in [
                ("locked", Desk::locked(&settings)),
                ("free", Desk::new(&settings, platform, library)),
            ] {
                let what = format!("{is}: {down}, {up}, {ends}");
                for _ in 0..2 {
                    desk.tap(&down);
                    assert!(desk.records(), "{what}");
                    desk.tap(&ends);
                    assert!(!desk.records(), "{what}");
                    assert_eq!(desk.circle(), REST, "{what}");
                    desk.finish();
                }
                assert_eq!(desk.did().len(), 4, "{what}");
                assert_eq!(desk.reached(), Vec::<String>::new(), "{what}");
            }
        }
    }
}
