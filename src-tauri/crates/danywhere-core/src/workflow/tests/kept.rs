//! The workflows worked out at a change of the settings and kept, so that
//! a press finds them made.

use std::sync::Arc;
use std::time::Instant;

use super::super::*;
use super::users_keys::users_keys;
use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation, SystemFacts};

/// A new installation's settings on macOS with the user's keys as the
/// defaults' and a second profile with the factory's.
fn settings_with_the_user_s_keys() -> AppSettings {
    let facts = SystemFacts {
        platform: Some(KeyPlatform::Macos),
        ..SystemFacts::default()
    };
    let mut settings = crate::settings::get_default_settings_for(&facts);
    let factory = crate::profiles::ProfileValues::from_settings(&settings);
    let users = users_keys();
    users.apply_to(&mut settings);
    settings.profiles = vec![
        crate::profiles::Profile::new("profile_1795300000001", "Mine", users),
        crate::profiles::Profile::new("profile_1795300000002", "Factory", factory),
    ];
    settings
}

#[test]
fn what_was_worked_out_at_a_change_is_what_a_press_gets() {
    let settings = settings_with_the_user_s_keys();
    let libraries = [
        KeyboardImplementation::HandyKeys,
        KeyboardImplementation::Tauri,
    ];
    let kept = KeptWorkflows::new();
    let took = kept.work_out(&settings, KeyPlatform::Macos, &libraries);
    eprintln!(
        "worked out {} layers with {} libraries in {:.1} ms",
        settings.profiles.len() + 1,
        libraries.len(),
        took.as_secs_f64() * 1000.0
    );
    for profile in std::iter::once(None).chain(settings.profiles.iter().map(Some)) {
        let now = crate::app_profiles::with_values(&settings, profile.map(|p| &p.values));
        for library in libraries {
            let first = kept.of(&now, KeyPlatform::Macos, library);
            let again = kept.of(&now, KeyPlatform::Macos, library);
            assert!(Arc::ptr_eq(&first, &again), "{library:?}: kept once");
            assert!(first.runs, "{library:?}: runs");
        }
    }
    // Worked out again, nothing changed: nothing is made anew.
    let before = kept.of(
        &settings,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    kept.work_out(&settings, KeyPlatform::Macos, &libraries);
    let after = kept.of(
        &settings,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(Arc::ptr_eq(&before, &after));
    // A changed key is another workflow.
    let mut changed = settings.clone();
    changed.end_keys[0].shortcut = "ctrl+f9".to_string();
    let other = kept.of(
        &changed,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(!Arc::ptr_eq(&before, &other));
    // So is another hold time.
    let mut slower = settings.clone();
    slower.hold_threshold_ms += 100;
    let other = kept.of(
        &slower,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    assert!(!Arc::ptr_eq(&before, &other));
    assert_eq!(other.made.workflow.hold_ms, slower.hold_threshold_ms);
}

/// How long the user's keys take to work out, and to find kept.
#[test]
fn the_user_s_keys_are_worked_out_in_milliseconds() {
    let settings = settings_with_the_user_s_keys();
    let values = crate::profiles::ProfileValues::from_settings(&settings);
    let started = Instant::now();
    let rounds = 20;
    for _ in 0..rounds {
        make(
            &values,
            300,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        );
    }
    let making = started.elapsed() / rounds;
    let kept = KeptWorkflows::new();
    kept.of(
        &settings,
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
    );
    let started = Instant::now();
    for _ in 0..rounds {
        kept.of(
            &settings,
            KeyPlatform::Macos,
            KeyboardImplementation::HandyKeys,
        );
    }
    let finding = started.elapsed() / rounds;
    eprintln!(
        "the user's keys: made in {:.2} ms, found kept in {:.3} ms",
        making.as_secs_f64() * 1000.0,
        finding.as_secs_f64() * 1000.0
    );
    assert!(
        finding < making,
        "finding it kept is quicker than making it"
    );
}
