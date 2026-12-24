//! DanyWhere: what can't work about keys the person just chose for a
//! shortcut, said at once at the field, in the setup and in the settings
//! alike. The field asks before it keeps the keys (the command
//! `check_key_choice`), so a choice that can't work here isn't stored as if
//! it did, and what was set before stays until a working one is chosen.
//!
//! - Fn on Windows: the keyboard doesn't report it ([`KeyChoiceProblem::FnNotReported`]).
//! - A start or hold shortcut without Ctrl, Alt or ⌘/Win where it isn't
//!   registered (`key_combo::registration`): Windows and Linux, macOS
//!   without Accessibility.
//! - Keys another program has, where the system says so: the system's
//!   shortcuts (Tauri's plugin) on Linux, whose X11 grab fails with
//!   "already registered" then. macOS never says it (several programs may
//!   register the same keys there), and Windows with its keyboard hook, and
//!   macOS with Accessibility, hear the keys before any other program, so
//!   there is nothing to ask.
//! - Keys the system's shortcuts refuse for any other reason (a key X11
//!   doesn't know, say), and those Tauri's plugin has no name for or would
//!   take another key for (`key_combo::accelerator::cannot_take`):
//!   [`KeyChoiceProblem::CannotBeRegistered`], never said to be another
//!   program's.
//!
//! Entries already stored keep their state in their rows
//! (`src/lib/keyProblems.ts`): profiles move between computers.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::key_combo::registration::{fn_not_reported, key_registration, KeyRegistration};
use crate::settings::KeyboardImplementation;

/// Why keys chosen for a shortcut can't work on this computer.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeyChoiceProblem {
    /// Fn, which the keyboard doesn't report to Windows.
    FnNotReported,
    /// No Ctrl, Alt or ⌘/Win, and the system shortcuts that listen here
    /// would take the key from typing.
    NeedsModifierOnSystemShortcuts,
    /// No Ctrl, Alt or Win, on Windows and Linux with DanyWhere's own way
    /// of reading the keyboard.
    NeedsModifierHere,
    /// Another program has registered these keys.
    TakenElsewhere,
    /// The system's shortcuts refuse these keys for a reason that isn't
    /// another program's (a key the system doesn't know).
    CannotBeRegistered,
}

/// What the system's shortcuts answer about one combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemAnswer {
    /// It registers, or the system can't be asked.
    Free,
    /// The system says another program has it, and only that error says so.
    Taken,
    /// It refuses them for any other reason.
    CannotRegister,
}

/// The port that asks the system whether another program has the keys.
pub trait KeysTaken {
    /// Whether registering `combination` as a system shortcut fails since
    /// another program has it.
    fn taken_elsewhere(&self, combination: &str) -> bool;

    /// What the system answers about `combination`; a system that only
    /// knows whether another program has it never refuses otherwise.
    fn answer(&self, combination: &str) -> SystemAnswer {
        if self.taken_elsewhere(combination) {
            SystemAnswer::Taken
        } else {
            SystemAnswer::Free
        }
    }
}

/// DanyWhere: the system's answer for one combination, asked before the
/// settings' lock is taken: asking registers the keys for a moment, which
/// waits for the thread of the system's shortcuts, whose actions may want
/// that lock. Any other combination counts as free.
pub struct AskedBefore {
    combination: String,
    answer: SystemAnswer,
}

impl AskedBefore {
    /// Asks `system` about `combination` chosen for `binding_id` now, only
    /// where [`problem`] would ask it: asking registers the keys for a
    /// moment, which takes a key no rule lets through (the space bar alone)
    /// from typing.
    pub fn where_the_rule_asks(
        binding_id: &str,
        combination: &str,
        platform: KeyPlatform,
        implementation: KeyboardImplementation,
        system: &dyn KeysTaken,
    ) -> Self {
        let asks = before_the_system(binding_id, combination, platform, implementation)
            == Ok(AskSystem::Yes);
        Self {
            combination: combination.to_string(),
            answer: if asks {
                system.answer(combination)
            } else {
                SystemAnswer::Free
            },
        }
    }
}

impl KeysTaken for AskedBefore {
    fn taken_elsewhere(&self, combination: &str) -> bool {
        self.answer(combination) == SystemAnswer::Taken
    }

    fn answer(&self, combination: &str) -> SystemAnswer {
        if combination == self.combination {
            self.answer
        } else {
            SystemAnswer::Free
        }
    }
}

/// The code a change refuses `problem` with (`key-choice:fn_not_reported`),
/// which the window says in its words (`src/lib/shortcutRefusal.ts`).
pub fn refusal(problem: KeyChoiceProblem) -> String {
    let name = serde_json::to_value(problem)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default();
    format!("{REFUSAL_PREFIX}{name}")
}

/// The start of every code of [`refusal`].
pub const REFUSAL_PREFIX: &str = "key-choice:";

/// What can't work about `combination` chosen for `binding_id` on
/// `platform` with `implementation`; `None` when it can.
pub fn problem(
    binding_id: &str,
    combination: &str,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    system: &dyn KeysTaken,
) -> Option<KeyChoiceProblem> {
    match before_the_system(binding_id, combination, platform, implementation) {
        Err(problem) => Some(problem),
        Ok(AskSystem::No) => None,
        Ok(AskSystem::Yes) => match system.answer(combination) {
            SystemAnswer::Free => None,
            SystemAnswer::Taken => Some(KeyChoiceProblem::TakenElsewhere),
            SystemAnswer::CannotRegister => Some(KeyChoiceProblem::CannotBeRegistered),
        },
    }
}

/// Whether the system is asked about keys that pass every rule of their
/// own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AskSystem {
    Yes,
    No,
}

/// [`problem`]'s rules before the system: the problem they find, or
/// whether the system is to be asked then.
fn before_the_system(
    binding_id: &str,
    combination: &str,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
) -> Result<AskSystem, KeyChoiceProblem> {
    if implementation == KeyboardImplementation::None {
        return Ok(AskSystem::No);
    }
    if fn_not_reported(combination, platform) {
        return Err(KeyChoiceProblem::FnNotReported);
    }
    match key_registration(binding_id, combination, platform, implementation) {
        KeyRegistration::NeedsModifierOnSystemShortcuts => {
            return Err(KeyChoiceProblem::NeedsModifierOnSystemShortcuts)
        }
        KeyRegistration::NeedsModifierHere => return Err(KeyChoiceProblem::NeedsModifierHere),
        KeyRegistration::FnNotReported => return Err(KeyChoiceProblem::FnNotReported),
        KeyRegistration::Plain | KeyRegistration::TapThrough => {}
    }
    if implementation == KeyboardImplementation::Tauri
        && crate::key_combo::accelerator::cannot_take(combination, platform)
    {
        return Err(KeyChoiceProblem::CannotBeRegistered);
    }
    let asks_the_system =
        implementation == KeyboardImplementation::Tauri && platform != KeyPlatform::Windows;
    Ok(if asks_the_system {
        AskSystem::Yes
    } else {
        AskSystem::No
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use KeyChoiceProblem::*;
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyboardImplementation::{HandyKeys, Tauri};

    const START: &str = "start_key:start";
    const HOLD: &str = "hold_key:hold_1795300000001";
    const END: &str = "end_key:end_1795307930035";
    const PASTE_LAST: &str = "paste_last_transcript";

    /// The system as a test sets it: the combinations another program has,
    /// and every question asked.
    #[derive(Default)]
    struct FakeSystem {
        taken: Vec<&'static str>,
        asked: RefCell<Vec<String>>,
    }

    impl KeysTaken for FakeSystem {
        fn taken_elsewhere(&self, combination: &str) -> bool {
            self.asked.borrow_mut().push(combination.to_string());
            self.taken.contains(&combination)
        }
    }

    fn taken(combination: &'static str) -> FakeSystem {
        FakeSystem {
            taken: vec![combination],
            ..Default::default()
        }
    }

    /// A system that refuses keys for a reason that isn't another
    /// program's: the keys can't be registered here, and that is what the
    /// field says, not "another program uses them".
    struct Refusing;

    impl KeysTaken for Refusing {
        fn taken_elsewhere(&self, _combination: &str) -> bool {
            false
        }
        fn answer(&self, _combination: &str) -> SystemAnswer {
            SystemAnswer::CannotRegister
        }
    }

    #[test]
    fn keys_the_system_refuses_for_another_reason_cannot_be_registered_here() {
        assert_eq!(
            problem(START, "ctrl+alt+d", Linux, Tauri, &Refusing),
            Some(CannotBeRegistered)
        );
        assert_eq!(
            problem(START, "ctrl+alt+d", Linux, Tauri, &taken("ctrl+alt+d")),
            Some(TakenElsewhere)
        );
        let before = AskedBefore::where_the_rule_asks(START, "ctrl+alt+d", Linux, Tauri, &Refusing);
        assert_eq!(
            problem(START, "ctrl+alt+d", Linux, Tauri, &before),
            Some(CannotBeRegistered)
        );
        assert!(!before.taken_elsewhere("ctrl+alt+d"));
        assert_eq!(before.answer("ctrl+alt+e"), SystemAnswer::Free);
        assert_eq!(
            refusal(CannotBeRegistered),
            "key-choice:cannot_be_registered"
        );
        // Where nobody is asked, nothing is refused.
        assert_eq!(
            problem(START, "ctrl+alt+d", Windows, Tauri, &Refusing),
            None
        );
    }

    /// A key the system's shortcuts have no name for, or would take another
    /// key for, is refused at the field on every system, whatever the system
    /// would answer; handy-keys takes it.
    #[test]
    fn a_key_the_systems_shortcuts_cannot_take_is_refused_at_the_field() {
        for (combination, platform) in [
            ("ctrl+alt+numlock", Linux),
            ("ctrl+alt+'", Linux),
            ("ctrl+alt+keypadenter", Linux),
            ("ctrl+alt+keypadequals", Windows),
            ("ctrl+alt+menu", Windows),
            ("ctrl+alt+keypadcomma", Macos),
        ] {
            for binding in [START, END, PASTE_LAST] {
                let system = FakeSystem::default();
                assert_eq!(
                    problem(binding, combination, platform, Tauri, &system),
                    Some(CannotBeRegistered),
                    "{binding} {combination} {platform:?}"
                );
                assert!(system.asked.borrow().is_empty(), "{combination}: asked");
                assert_eq!(
                    problem(binding, combination, platform, HandyKeys, &system),
                    None
                );
            }
        }
        for (combination, platform) in [
            ("ctrl+alt+numlock", Windows),
            ("ctrl+alt+'", Macos),
            ("ctrl+alt+keypad1", Linux),
            ("ctrl+alt+forwarddelete", Windows),
        ] {
            assert_eq!(
                problem(START, combination, platform, Tauri, &FakeSystem::default()),
                None,
                "{combination} {platform:?}"
            );
        }
    }

    #[test]
    fn an_answer_asked_before_is_the_systems_for_its_combination_only() {
        let system = taken("ctrl+alt+d");
        let asked = AskedBefore::where_the_rule_asks(START, "ctrl+alt+d", Linux, Tauri, &system);
        assert!(asked.taken_elsewhere("ctrl+alt+d"));
        assert!(!asked.taken_elsewhere("ctrl+alt+e"));
        assert_eq!(
            *system.asked.borrow(),
            ["ctrl+alt+d"],
            "asked once, at once"
        );
        let free = AskedBefore::where_the_rule_asks(
            START,
            "ctrl+alt+d",
            Linux,
            Tauri,
            &FakeSystem::default(),
        );
        assert!(!free.taken_elsewhere("ctrl+alt+d"));
    }

    /// Asked before, the system hears only what `problem` would ask it:
    /// never about keys a rule turns down before (asking registers them
    /// for a moment, and the space bar would be taken from typing), nor
    /// where it asks nobody.
    #[test]
    fn asked_before_asks_the_system_only_where_the_rule_would() {
        for (binding, combination, platform, implementation) in [
            (START, "space", Linux, Tauri),
            (START, "fn+f5", Windows, Tauri),
            (START, "ctrl+alt+d", Windows, Tauri),
            (START, "ctrl+alt+d", Linux, HandyKeys),
            (START, "ctrl+alt+d", Macos, HandyKeys),
            (START, "ctrl+alt+d", Linux, KeyboardImplementation::None),
        ] {
            let system = taken(combination);
            let asked = AskedBefore::where_the_rule_asks(
                binding,
                combination,
                platform,
                implementation,
                &system,
            );
            assert!(
                system.asked.borrow().is_empty(),
                "{binding} {combination} {platform:?} {implementation:?}: asked"
            );
            assert!(!asked.taken_elsewhere(combination));
            let rule = taken(combination);
            let _ = problem(binding, combination, platform, implementation, &rule);
            assert!(
                rule.asked.borrow().is_empty(),
                "the rule asks {combination}"
            );
        }
        for (binding, combination, platform) in [
            (START, "ctrl+alt+d", Linux),
            (END, "enter", Macos),
            (PASTE_LAST, "ctrl+shift+v", Linux),
        ] {
            let system = taken(combination);
            let asked =
                AskedBefore::where_the_rule_asks(binding, combination, platform, Tauri, &system);
            assert_eq!(*system.asked.borrow(), [combination]);
            assert!(asked.taken_elsewhere(combination));
        }
    }

    #[test]
    fn fn_is_refused_on_windows_for_every_shortcut() {
        for binding in [START, HOLD, END, PASTE_LAST] {
            for implementation in [HandyKeys, Tauri] {
                assert_eq!(
                    problem(
                        binding,
                        "ctrl+fn+space",
                        Windows,
                        implementation,
                        &FakeSystem::default()
                    ),
                    Some(FnNotReported),
                    "{binding} {implementation:?}"
                );
            }
        }
    }

    #[test]
    fn fn_works_on_macos_and_linux() {
        let system = FakeSystem::default();
        assert_eq!(
            problem(HOLD, "ctrl+fn+space", Macos, HandyKeys, &system),
            None
        );
        assert_eq!(problem(START, "fn", Macos, HandyKeys, &system), None);
        assert_eq!(
            problem(HOLD, "ctrl+fn+space", Linux, HandyKeys, &system),
            None
        );
    }

    #[test]
    fn a_key_without_ctrl_alt_or_win_is_refused_where_it_is_not_registered() {
        let system = FakeSystem::default();
        for (platform, implementation, expected) in [
            (Windows, HandyKeys, NeedsModifierHere),
            (Linux, HandyKeys, NeedsModifierHere),
            (Linux, Tauri, NeedsModifierOnSystemShortcuts),
            (Macos, Tauri, NeedsModifierOnSystemShortcuts),
            (Windows, Tauri, NeedsModifierOnSystemShortcuts),
        ] {
            for binding in [START, HOLD] {
                assert_eq!(
                    problem(binding, "f8", platform, implementation, &system),
                    Some(expected),
                    "{binding} {platform:?} {implementation:?}"
                );
            }
        }
    }

    #[test]
    fn macos_with_accessibility_takes_a_key_without_a_modifier() {
        let system = FakeSystem::default();
        assert_eq!(problem(HOLD, "f8", Macos, HandyKeys, &system), None);
        assert_eq!(problem(START, "f8", Macos, HandyKeys, &system), None);
    }

    #[test]
    fn an_end_shortcut_needs_no_modifier() {
        // It is taken only while a recording runs.
        let system = FakeSystem::default();
        assert_eq!(problem(END, "return", Windows, HandyKeys, &system), None);
    }

    #[test]
    fn keys_another_program_has_are_refused_where_the_system_says_so() {
        for platform in [Linux, Macos] {
            for binding in [START, HOLD, END, PASTE_LAST] {
                assert_eq!(
                    problem(
                        binding,
                        "ctrl+alt+space",
                        platform,
                        Tauri,
                        &taken("ctrl+alt+space")
                    ),
                    Some(TakenElsewhere),
                    "{binding} {platform:?}"
                );
            }
        }
        let free = FakeSystem::default();
        assert_eq!(problem(START, "ctrl+alt+space", Linux, Tauri, &free), None);
        assert_eq!(free.asked.borrow().as_slice(), ["ctrl+alt+space"]);
    }

    #[test]
    fn where_danywhere_reads_the_keyboard_itself_nobody_is_asked() {
        for platform in [Windows, Macos, Linux] {
            let system = taken("ctrl+alt+space");
            assert_eq!(
                problem(START, "ctrl+alt+space", platform, HandyKeys, &system),
                None
            );
            assert!(system.asked.borrow().is_empty(), "{platform:?}");
        }
    }

    #[test]
    fn keys_that_fail_a_rule_of_their_own_are_not_tried_on_the_system() {
        let system = taken("f8");
        assert_eq!(
            problem(START, "f8", Linux, Tauri, &system),
            Some(NeedsModifierOnSystemShortcuts)
        );
        assert!(system.asked.borrow().is_empty());
    }

    #[test]
    fn a_refusal_names_its_problem() {
        assert_eq!(refusal(FnNotReported), "key-choice:fn_not_reported");
        assert_eq!(refusal(TakenElsewhere), "key-choice:taken_elsewhere");
    }

    #[test]
    fn without_any_way_of_listening_nothing_is_refused() {
        let system = taken("f8");
        let none = KeyboardImplementation::None;
        assert_eq!(problem(START, "f8", Linux, none, &system), None);
    }
}
