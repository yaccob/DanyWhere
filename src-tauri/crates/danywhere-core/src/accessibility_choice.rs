//! DanyWhere: the user's choice about the macOS Accessibility permission,
//! and what that choice alone decides (strand W4c, 2026-12-02): whether
//! DanyWhere runs in the mode without it, and whether it may simulate key
//! presses. Neither asks macOS. `accessibility::AccessibilityState` asks
//! these questions too and adds macOS's answer where a question needs it,
//! so the rule stays in one place while the core needs no adapter.
//!
//! The choice is made by "Continue without Accessibility" in onboarding
//! ([`apply_no_accessibility_mode`]), which stores
//! `AppSettings::accessibility_skipped`; nothing resets it.

use crate::settings::{self, AppSettings, ClipboardHandling, KeyboardImplementation, PasteMethod};

/// The user's choice about Accessibility, from the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessibilityChoice {
    /// The user chose to continue without Accessibility.
    skipped: bool,
}

impl AccessibilityChoice {
    /// The choice `settings` store.
    pub fn of(settings: &AppSettings) -> Self {
        Self::from_skipped(settings.accessibility_skipped)
    }

    /// The choice to continue without Accessibility (`skipped`), or not.
    pub const fn from_skipped(skipped: bool) -> Self {
        Self { skipped }
    }

    /// The mode without Accessibility is on: the user chose it in
    /// onboarding. Then shortcuts go through the Tauri backend, and on macOS
    /// a dictation waits for the "Insert Last Dictation" service, whose
    /// shortcut is the one of "Paste Last Transcript".
    pub fn runs_without_accessibility(self) -> bool {
        self.skipped
    }

    /// Whether DanyWhere may simulate key presses (Enigo): the paste
    /// keystroke and the key presses after a paste. Only the choice counts:
    /// without it macOS would ask for the permission again on every launch.
    /// A Mac that took the permission back without the user choosing the
    /// mode still tries, and the paste fails (`NoticeCode::PasteFailed`).
    pub fn can_simulate_input(self) -> bool {
        !self.skipped
    }
}

/// Configure `settings` to work without the macOS Accessibility permission.
///
/// Without it, handy-keys' event tap receives no key events and simulated
/// paste is blocked. The Tauri backend registers hotkeys through Carbon,
/// which needs no permission, and the transcript is left on the clipboard
/// for the user to paste. Shortcuts the Tauri backend can't register (e.g.
/// `fn`) are reset to their defaults. The factory end shortcuts that press a
/// key lose those ends, as nothing can press it
/// (`end_keys::drop_factory_key_presses`); a list of the user's own stays,
/// and so does one whose change would reach a workflow the user changed
/// (`workflow::stored::leaves_changed`): what of it can't be registered
/// then isn't.
///
/// Returns the IDs of bindings that were reset to their defaults.
pub fn apply_no_accessibility_mode(settings: &mut AppSettings) -> Vec<String> {
    settings.accessibility_skipped = true;
    settings.paste_method = PasteMethod::None;
    settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    let mut dropped = settings.clone();
    crate::end_keys::drop_factory_key_presses(&mut dropped.end_keys);
    if crate::workflow::stored::leaves_changed(settings, &dropped, settings::system_platform()) {
        *settings = dropped;
    }

    let defaults = settings::get_default_settings().bindings;
    // DanyWhere: the start and hold shortcuts, too (`start_keys`).
    let mut reset = crate::start_keys::reset_invalid_keys(settings, |keys| {
        KeyboardImplementation::Tauri.check_shortcut(keys).is_ok()
    });
    for (id, binding) in settings.bindings.iter_mut() {
        let Some(default) = defaults.get(id) else {
            continue;
        };
        // DanyWhere: no combination is valid for every implementation.
        if !binding.current_binding.trim().is_empty()
            && KeyboardImplementation::Tauri
                .check_shortcut(&binding.current_binding)
                .is_err()
        {
            binding.current_binding = default.current_binding.clone();
            reset.push(id.clone());
        }
    }
    reset.sort();
    reset
}

/// Setting both parts of the Accessibility state in tests, without the real
/// permission: the choice, and macOS's answer as `accessibility` reads it.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::cell::Cell;

    use crate::settings::{get_default_settings, AppSettings};

    thread_local! {
        static TRUSTED: Cell<bool> = const { Cell::new(true) };
        static ASKED: Cell<usize> = const { Cell::new(0) };
    }

    /// Every combination of the user's choice and macOS's answer, as
    /// `(skipped, trusted)`.
    pub const STATES: [(bool, bool); 4] =
        [(false, true), (false, false), (true, true), (true, false)];

    /// macOS's answer in this test thread, counted
    /// (`accessibility::system_trusted` in tests).
    pub fn answer() -> bool {
        ASKED.with(|asked| asked.set(asked.get() + 1));
        TRUSTED.with(Cell::get)
    }

    /// Runs `f` with macOS answering `trusted` in this thread (`true`
    /// otherwise, as on systems without the permission).
    pub fn with_system_trusted<R>(trusted: bool, f: impl FnOnce() -> R) -> R {
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                TRUSTED.with(|answer| answer.set(self.0));
            }
        }
        let _restore = Restore(TRUSTED.with(|answer| answer.replace(trusted)));
        f()
    }

    /// `f`'s result and how often it asked macOS.
    pub fn times_asked<R>(f: impl FnOnce() -> R) -> (R, usize) {
        let before = ASKED.with(Cell::get);
        let result = f();
        (result, ASKED.with(Cell::get) - before)
    }

    /// `settings` with only the stored choice set to `skipped`: everything
    /// else, the paste method included, stays as it is.
    pub fn with_choice(mut settings: AppSettings, skipped: bool) -> AppSettings {
        settings.accessibility_skipped = skipped;
        settings
    }

    /// The default settings as onboarding leaves them after "Continue
    /// without Accessibility".
    pub fn settings_without_accessibility() -> AppSettings {
        let mut settings = get_default_settings();
        super::apply_no_accessibility_mode(&mut settings);
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{settings_without_accessibility, with_choice};
    use super::AccessibilityChoice;
    use crate::settings::get_default_settings;

    #[test]
    fn by_default_the_choice_is_to_run_with_accessibility() {
        let choice = AccessibilityChoice::of(&get_default_settings());
        assert!(!choice.runs_without_accessibility());
        assert!(choice.can_simulate_input());
    }

    #[test]
    fn continuing_without_accessibility_is_the_mode_without_key_presses() {
        let choice = AccessibilityChoice::of(&settings_without_accessibility());
        assert!(choice.runs_without_accessibility());
        assert!(!choice.can_simulate_input());
    }

    #[test]
    fn only_the_stored_choice_counts() {
        for skipped in [false, true] {
            let choice = AccessibilityChoice::of(&with_choice(get_default_settings(), skipped));
            assert_eq!(choice, AccessibilityChoice::from_skipped(skipped));
            assert_eq!(choice.runs_without_accessibility(), skipped);
            assert_eq!(choice.can_simulate_input(), !skipped);
        }
    }
}
