//! DanyWhere: how a start or hold shortcut's combination is registered on
//! this computer (user, 2026-12-06; sidecar notes
//! `2026-12-06_0545_haltetasten-loeschen-und-nachbearbeitung-je-taste`,
//! sections 5 and 6, and `2026-12-06_0715_auftrag-haltetaste-durchreichen`).
//!
//! - A hold shortcut that is no start shortcut, with a keyboard key, is
//!   registered **tap-through** where that is switched on: its short press
//!   reaches the app in front as if DanyWhere weren't there (T2). For now
//!   only on macOS with handy-keys (P1 (b)).
//! - A start or hold shortcut **without Ctrl, Alt or ⌘/Win** (Shift and Fn
//!   don't count: with them a key still types) is **not registered** where
//!   it would take that key from typing for good: on system shortcuts
//!   (Tauri's plugin: Linux out of the box, macOS without Accessibility, the
//!   Secure Input fallback), which can't hand a tap back, and on Windows and
//!   Linux with handy-keys until tap-through has been checked there for
//!   real. Its entry stays in the list, since profiles move between
//!   computers; its row says why.
//! - Everything else registers as it always did.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Hotkey, Key, Modifiers};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// How a start or hold shortcut's combination is registered here.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeyRegistration {
    /// As a shortcut that takes its key at once.
    Plain,
    /// A hold shortcut's: its short press reaches the app in front.
    TapThrough,
    /// Not registered: no Ctrl, Alt or ⌘/Win, and the system shortcuts that
    /// listen here would take the key from typing.
    NeedsModifierOnSystemShortcuts,
    /// Not registered: no Ctrl, Alt or Win, and handing a tap back isn't
    /// switched on for this system yet.
    NeedsModifierHere,
    /// Not registered: Fn, which the keyboard doesn't report to Windows.
    FnNotReported,
}

impl KeyRegistration {
    /// Whether the combination is registered at all.
    pub fn registers(self) -> bool {
        matches!(self, Self::Plain | Self::TapThrough)
    }

    /// What registering a combination that isn't registered here answers:
    /// a marker for the log (the settings page works the rule out itself,
    /// `src/lib/keyRegistration.ts`); `None` when it registers.
    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Plain | Self::TapThrough => None,
            Self::NeedsModifierOnSystemShortcuts => Some(NEEDS_MODIFIER_ON_SYSTEM_SHORTCUTS),
            Self::NeedsModifierHere => Some(NEEDS_MODIFIER_HERE),
            Self::FnNotReported => Some(FN_NOT_REPORTED),
        }
    }
}

/// [`KeyRegistration::refusal`] of
/// [`KeyRegistration::NeedsModifierOnSystemShortcuts`].
pub const NEEDS_MODIFIER_ON_SYSTEM_SHORTCUTS: &str = "needs-modifier-on-system-shortcuts";
/// [`KeyRegistration::refusal`] of [`KeyRegistration::NeedsModifierHere`].
pub const NEEDS_MODIFIER_HERE: &str = "needs-modifier-here";
/// [`KeyRegistration::refusal`] of [`KeyRegistration::FnNotReported`].
pub const FN_NOT_REPORTED: &str = "fn-not-reported";

/// Whether `combination` holds Fn where the keyboard doesn't report it:
/// on Windows, the keyboard's own firmware handles Fn and no program hears
/// it, so a combination with it never fires there.
pub fn fn_not_reported(combination: &str, platform: KeyPlatform) -> bool {
    platform == KeyPlatform::Windows
        && combination
            .parse::<Hotkey>()
            .is_ok_and(|hotkey| hotkey.modifiers.contains(Modifiers::FN))
}

/// How the start or hold shortcut registered as `binding_id`
/// (`start_keys::bindings_to_register`: `hold_key:` only when no start
/// shortcut has the combination) with `combination` is registered on
/// `platform` with `implementation`, and so a start added at rest under a
/// binding of its own. A key of another circle without a recording needs no
/// modifier. Other bindings register as they always did.
pub fn key_registration(
    binding_id: &str,
    combination: &str,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
) -> KeyRegistration {
    // A start a person added at rest (`workflow::decide::binding_of_exit`)
    // is registered as a start shortcut of the lists is.
    let is_start = crate::start_keys::start_id_of(binding_id).is_some()
        || crate::workflow::decide::is_exit_binding(binding_id);
    let is_hold = crate::start_keys::hold_id_of(binding_id).is_some();
    // A key of another circle without a recording than rest
    // (`workflow::decide::binding_in_state`) may be a letter alone: it is
    // taken only while that circle applies.
    if crate::workflow::decide::is_state_binding(binding_id) {
        return if implementation != KeyboardImplementation::None
            && fn_not_reported(combination, platform)
        {
            KeyRegistration::FnNotReported
        } else {
            KeyRegistration::Plain
        };
    }
    if !is_start && !is_hold {
        return KeyRegistration::Plain;
    }
    if implementation != KeyboardImplementation::None && fn_not_reported(combination, platform) {
        return KeyRegistration::FnNotReported;
    }
    let guarded = has_typing_guard(combination);
    match implementation {
        KeyboardImplementation::None => KeyRegistration::Plain,
        KeyboardImplementation::Tauri if !guarded => {
            KeyRegistration::NeedsModifierOnSystemShortcuts
        }
        KeyboardImplementation::Tauri => KeyRegistration::Plain,
        KeyboardImplementation::HandyKeys => match platform {
            KeyPlatform::Macos if is_hold && has_keyboard_key(combination) => {
                KeyRegistration::TapThrough
            }
            KeyPlatform::Macos => KeyRegistration::Plain,
            KeyPlatform::Windows | KeyPlatform::Linux if !guarded => {
                KeyRegistration::NeedsModifierHere
            }
            KeyPlatform::Windows | KeyPlatform::Linux => KeyRegistration::Plain,
        },
    }
}

/// Whether `combination` holds Ctrl, Alt (⌥) or ⌘/Win: with none of them,
/// its key types. An unreadable combination counts as having one (its
/// registration fails on its own).
pub fn has_typing_guard(combination: &str) -> bool {
    match combination.parse::<Hotkey>() {
        Ok(hotkey) => hotkey
            .modifiers
            .intersects(Modifiers::CTRL | Modifiers::OPT | Modifiers::CMD),
        Err(_) => true,
    }
}

/// Whether `combination` has a keyboard key (not modifiers alone, not a
/// mouse button): only such a key can be handed back to the app.
pub(super) fn has_keyboard_key(combination: &str) -> bool {
    match combination.parse::<Hotkey>() {
        Ok(hotkey) => !matches!(
            hotkey.key,
            None | Some(
                Key::MouseLeft | Key::MouseRight | Key::MouseMiddle | Key::MouseX1 | Key::MouseX2
            )
        ),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyRegistration::*;
    use KeyboardImplementation::{HandyKeys, Tauri};

    const HOLD: &str = "hold_key:hold_space";
    const START: &str = "start_key:start";

    #[test]
    fn on_macos_with_handy_keys_a_hold_shortcut_alone_is_tap_through() {
        assert_eq!(
            key_registration(HOLD, "space", Macos, HandyKeys),
            TapThrough
        );
        assert_eq!(
            key_registration(HOLD, "ctrl+shift+space", Macos, HandyKeys),
            TapThrough
        );
        assert_eq!(key_registration(HOLD, "f5", Macos, HandyKeys), TapThrough);
    }

    #[test]
    fn a_start_shortcut_registers_as_it_always_did() {
        assert_eq!(
            key_registration(START, "ctrl+space", Macos, HandyKeys),
            Plain
        );
        assert_eq!(key_registration(START, "space", Macos, HandyKeys), Plain);
    }

    #[test]
    fn modifiers_alone_and_mouse_buttons_can_t_be_handed_back() {
        assert_eq!(
            key_registration(HOLD, "option_right", Macos, HandyKeys),
            Plain
        );
        assert_eq!(key_registration(HOLD, "fn", Macos, HandyKeys), Plain);
        assert_eq!(
            key_registration(HOLD, "ctrl+mousemiddle", Macos, HandyKeys),
            Plain
        );
    }

    #[test]
    fn system_shortcuts_take_no_key_without_ctrl_alt_or_cmd() {
        // Before 2026-12-06 Space alone registered here and took every
        // space from typing (ROADMAP section 3, point 9).
        for platform in [Linux, Macos, Windows] {
            assert_eq!(
                key_registration(HOLD, "space", platform, Tauri),
                NeedsModifierOnSystemShortcuts
            );
            assert_eq!(
                key_registration(START, "f5", platform, Tauri),
                NeedsModifierOnSystemShortcuts
            );
            assert_eq!(
                key_registration(START, "shift+space", platform, Tauri),
                NeedsModifierOnSystemShortcuts,
                "Shift doesn't keep a key from typing"
            );
            assert_eq!(key_registration(HOLD, "ctrl+space", platform, Tauri), Plain);
            assert_eq!(key_registration(START, "alt+d", platform, Tauri), Plain);
        }
    }

    #[test]
    fn windows_and_linux_with_handy_keys_wait_for_a_real_check() {
        for platform in [Linux, Windows] {
            assert_eq!(
                key_registration(HOLD, "space", platform, HandyKeys),
                NeedsModifierHere
            );
            assert_eq!(
                key_registration(START, "f13", platform, HandyKeys),
                NeedsModifierHere
            );
            // With a modifier: as always, without tap-through yet.
            assert_eq!(
                key_registration(HOLD, "ctrl+shift+space", platform, HandyKeys),
                Plain
            );
        }
    }

    #[test]
    fn windows_registers_no_combination_with_fn_whatever_listens() {
        for implementation in [HandyKeys, Tauri] {
            for combination in ["fn+space", "ctrl+fn+space", "fn", "ctrl+function+f5"] {
                for binding in [HOLD, START] {
                    assert_eq!(
                        key_registration(binding, combination, Windows, implementation),
                        FnNotReported,
                        "{binding} {combination} {implementation:?}"
                    );
                }
            }
        }
        // Elsewhere Fn is a modifier like Shift.
        assert_eq!(
            key_registration(HOLD, "ctrl+fn+space", Linux, HandyKeys),
            Plain
        );
        assert_eq!(key_registration(HOLD, "fn", Macos, HandyKeys), Plain);
        assert!(!fn_not_reported("ctrl+space", Windows));
        assert!(!fn_not_reported("f5", Windows), "a function key isn't Fn");
        assert_eq!(FnNotReported.refusal(), Some(FN_NOT_REPORTED));
    }

    #[test]
    fn other_shortcuts_and_no_shortcuts_at_all_are_left_alone() {
        assert_eq!(key_registration("cancel", "escape", Linux, Tauri), Plain);
        assert_eq!(
            key_registration("paste_last", "f9", Windows, HandyKeys),
            Plain
        );
        assert_eq!(
            key_registration(HOLD, "space", Linux, KeyboardImplementation::None),
            Plain
        );
    }

    /// The table the settings page's copy of the rule is checked against
    /// too (`src/lib/keyRegistration.test.ts`).
    #[test]
    fn every_shared_case_registers_as_the_settings_page_expects() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("registration_cases.json")).expect("the table");
        let cases = table["cases"].as_array().expect("its cases");
        assert!(cases.len() > 40, "too few cases: {}", cases.len());
        for case in cases {
            let text = |field: &str| case[field].as_str().expect(field).to_string();
            let combination = text("combination");
            let binding = if text("kind") == "start" || case["also_start"] == true {
                format!("start_key:start_{combination}")
            } else {
                format!("hold_key:hold_{combination}")
            };
            let platform = KeyPlatform::named(&text("platform"));
            let implementation = match text("implementation").as_str() {
                "handy_keys" => HandyKeys,
                "tauri" => Tauri,
                _ => KeyboardImplementation::None,
            };
            let expected: KeyRegistration =
                serde_json::from_value(case["expected"].clone()).expect("an expected value");
            assert_eq!(
                key_registration(&binding, &combination, platform, implementation),
                expected,
                "{case}"
            );
        }
    }

    #[test]
    fn a_combination_left_unregistered_says_why() {
        assert_eq!(
            NeedsModifierOnSystemShortcuts.refusal(),
            Some(NEEDS_MODIFIER_ON_SYSTEM_SHORTCUTS)
        );
        assert_eq!(NeedsModifierHere.refusal(), Some(NEEDS_MODIFIER_HERE));
        assert_eq!(Plain.refusal(), None);
        assert_eq!(TapThrough.refusal(), None);
    }

    #[test]
    fn ctrl_alt_and_cmd_guard_a_key_from_typing_shift_and_fn_don_t() {
        assert!(has_typing_guard("ctrl+space"));
        assert!(has_typing_guard("option+space"));
        assert!(has_typing_guard("command+k"));
        assert!(has_typing_guard("super+k"));
        assert!(!has_typing_guard("space"));
        assert!(!has_typing_guard("shift+space"));
        assert!(!has_typing_guard("fn+space"));
    }
}
