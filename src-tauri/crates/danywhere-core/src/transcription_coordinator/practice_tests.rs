//! The keys the onboarding's exercise "Try It" chose, through the real
//! machine: tapped, they start a recording and end it, as the factory's do.

use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{get_default_settings_for, AppSettings, SystemFacts};
use crate::start_keys::{practice_change, roles_of, start_binding_id};

const CHOSEN: &str = "ctrl+alt+k";

/// A press or release of the first start shortcut's keys in `settings`,
/// with the roles the coordinator thread finds for them.
fn first_start(settings: &AppSettings, is_pressed: bool, at: Instant) -> InputEvent {
    let values = ProfileValues::from_settings(settings);
    let binding_id = start_binding_id(&values.start_keys[0].id);
    let roles = roles_of(
        &values,
        &binding_id,
        crate::instruction_keys::taken(settings),
    );
    InputEvent {
        hotkey_string: values.start_keys[0].shortcut.clone(),
        binding_id,
        is_pressed,
        hold_threshold: Duration::from_millis(300),
        external: None,
        received_at: at,
        roles,
    }
}

#[test]
fn the_chosen_keys_start_and_end_a_tapped_recording_on_every_system() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut settings = get_default_settings_for(&SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        });
        assert_eq!(
            practice_change(&mut settings, CHOSEN, platform),
            Ok(()),
            "{platform:?}"
        );
        assert_eq!(settings.start_keys[0].shortcut, CHOSEN, "{platform:?}");
        let end = settings
            .end_keys
            .iter()
            .find(|end| end.shortcut == CHOSEN)
            .map(|end| end.id.clone());

        let mut state = CoordinatorState::new();
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        assert!(
            matches!(
                state.on_input(first_start(&settings, true, at(0)), at(0)),
                Some(Effect::Start { .. })
            ),
            "{platform:?}: the tap starts"
        );
        assert!(state
            .on_input(first_start(&settings, false, at(120)), at(120))
            .is_none());
        assert!(state.on_grace_expired().is_none(), "{platform:?}");
        assert!(state.is_locked(), "{platform:?}: a tap locks");

        match state.on_input(first_start(&settings, true, at(4000)), at(4000)) {
            Some(Effect::Stop { end: choice, .. }) => assert_eq!(
                Some(choice),
                end.map(EndChoice::Key),
                "{platform:?}: it ends with the end on the chosen keys"
            ),
            other => panic!("{platform:?}: the second tap ends the recording, got {other:?}"),
        }
        assert_eq!(state.stage, Stage::Processing, "{platform:?}");
    }
}
