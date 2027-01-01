//! "Forward typed keys" on Linux: where it can work, which keys switch the
//! window, and that only a field known not to take a password is held for.

use super::*;
use crate::settings::KeyboardImplementation::{HandyKeys, Tauri};

const FACTS: LinuxFacts = LinuxFacts {
    library_runs: true,
    focus_readable: true,
};

#[test]
fn linux_holds_keys_only_with_read_the_keyboard_directly() {
    assert_eq!(
        availability(KeyPlatform::Linux, HandyKeys, false),
        Availability::Available
    );
    assert_eq!(
        availability(KeyPlatform::Linux, Tauri, false),
        Availability::NeedsKeyboardLibrary
    );
    assert_eq!(
        availability(KeyPlatform::Linux, KeyboardImplementation::None, false),
        Availability::NeedsKeyboardLibrary
    );
    // Accessibility is macOS's; Linux doesn't ask for it.
    assert_eq!(
        availability(KeyPlatform::Linux, HandyKeys, true),
        Availability::Available
    );
}

#[test]
fn on_linux_the_library_has_to_run_and_the_focused_field_has_to_be_readable() {
    let here = |keyboard, facts| availability_here(KeyPlatform::Linux, keyboard, false, facts);
    assert_eq!(here(HandyKeys, FACTS), Availability::Available);
    assert_eq!(
        here(
            HandyKeys,
            LinuxFacts {
                library_runs: false,
                ..FACTS
            }
        ),
        Availability::NeedsInputDevices
    );
    assert_eq!(
        here(
            HandyKeys,
            LinuxFacts {
                focus_readable: false,
                ..FACTS
            }
        ),
        Availability::NeedsFocusReading
    );
    // The library first: without it the focus is no question.
    assert_eq!(
        here(
            HandyKeys,
            LinuxFacts {
                library_runs: false,
                focus_readable: false
            }
        ),
        Availability::NeedsInputDevices
    );
    assert_eq!(
        here(
            Tauri,
            LinuxFacts {
                library_runs: false,
                focus_readable: false
            }
        ),
        Availability::NeedsKeyboardLibrary
    );
}

#[test]
fn the_linux_facts_change_nothing_on_macos() {
    let none = LinuxFacts {
        library_runs: false,
        focus_readable: false,
    };
    assert_eq!(
        availability_here(KeyPlatform::Macos, HandyKeys, false, none),
        availability(KeyPlatform::Macos, HandyKeys, false)
    );
    assert_eq!(
        availability_here(KeyPlatform::Windows, HandyKeys, false, none),
        availability(KeyPlatform::Windows, HandyKeys, false)
    );
}

#[test]
fn keys_are_held_on_linux_with_read_the_keyboard_directly() {
    let mut settings = crate::settings::get_default_settings();
    settings.keyboard_implementation = HandyKeys;
    assert!(applies(true, &settings, KeyPlatform::Linux));
    settings.keyboard_implementation = Tauri;
    assert!(!applies(true, &settings, KeyPlatform::Linux));
}

#[test]
fn the_window_switches_of_gnome_and_kde_are_named() {
    let keys = switch_keys(KeyPlatform::Linux);
    for key in [
        // Both desktops: windows and applications.
        "Alt+Tab",
        "Alt+Shift+Tab",
        "Alt+Grave",
        "Alt+Shift+Grave",
        // GNOME: the overview, every Super combination (workspaces, Super+L)
        // and switching windows at once.
        "Super",
        "Alt+Escape",
        "Alt+Shift+Escape",
        "Ctrl+Alt+Tab",
        // GNOME: the system's controls at once; KDE: closing a window by
        // force and what runs on the system.
        "Ctrl+Alt+Escape",
        "Ctrl+Alt+Shift+Escape",
        "Ctrl+Escape",
        // Workspaces (GNOME, KDE).
        "Ctrl+Alt+Left",
        "Ctrl+Alt+Right",
        "Ctrl+Alt+Up",
        "Ctrl+Alt+Down",
        "Ctrl+F1",
        "Ctrl+F4",
        // Locking the screen (KDE), logging out, the launchers.
        "Ctrl+Alt+L",
        "Ctrl+Alt+Delete",
        "Alt+F2",
        "Alt+Space",
        // The consoles.
        "Ctrl+Alt+F1",
        "Ctrl+Alt+F12",
    ] {
        assert!(keys.contains(&key), "{key} missing from {keys:?}");
    }
}

#[test]
fn only_a_field_known_not_to_take_a_password_is_held_for() {
    assert!(may_hold(FieldLook::NotSecret));
    assert!(!may_hold(FieldLook::Secret));
    assert!(!may_hold(FieldLook::Unknown));
}
