//! A key that is down while the profile changes: its release comes, and it
//! is let go of then, whatever the other profile's keys do meanwhile.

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
