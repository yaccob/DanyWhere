//! DanyWhere: the first setup's key test, in the step "Try it out!". The
//! person presses the keys they practise with while DanyWhere's own window
//! is in front, so the window sees a press that DanyWhere's shortcuts don't
//! hear. This says the one reason it knows why such a press didn't reach
//! DanyWhere ([`Unheard`]), and whether it is known before the first press
//! ([`KeyTestReason::before_press`]), so the step can say it at once.
//!
//! The rules about the keys themselves are [`crate::key_choice`]'s, asked
//! here and not copied: Fn on Windows, no Ctrl, Alt or ⌘/Win where that
//! isn't registered, keys another program has. Beside them stand two
//! reasons that aren't about the keys: Linux on Wayland with the system's
//! shortcuts, where the desktop hands out the shortcuts, and macOS Secure
//! Input. What the window says of them is its own
//! (`src/components/onboarding/screens/KeyTest.tsx`).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::KeyPlatform;
use crate::key_choice::{self, KeyChoiceProblem, KeysTaken};
use crate::settings::KeyboardImplementation;

/// Why a press of the practised keys doesn't reach DanyWhere.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unheard {
    /// What [`key_choice::problem`] finds about the keys.
    Keys { problem: KeyChoiceProblem },
    /// Linux on Wayland, where DanyWhere listens through the system's
    /// shortcuts: the desktop hands out the shortcuts, and an app gets keys
    /// across the desktop only from it. `command` is what a desktop's
    /// shortcut runs ([`desktop_command`]).
    Desktop { command: String },
    /// macOS Secure Input is on: the app that probably holds it, where
    /// macOS names one.
    SecureInput { holder: Option<String> },
}

/// The reason the step says, and when.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct KeyTestReason {
    pub unheard: Unheard,
    /// Known before any press: the step says it at once, not only after a
    /// press the window saw and DanyWhere didn't hear.
    pub before_press: bool,
}

/// What the system says beside the keys, as the app reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTestFacts {
    pub platform: KeyPlatform,
    pub implementation: KeyboardImplementation,
    /// The session is a Wayland session (Linux only).
    pub wayland: bool,
    /// Secure Input is on (macOS only), with the app that probably holds
    /// it; `None` while it is off.
    pub secure_input: Option<Option<String>>,
    /// The AppImage's file DanyWhere runs from (`APPIMAGE`, Linux only);
    /// `None` for a package that puts `danywhere` on the path.
    pub appimage: Option<String>,
}

/// The command a desktop's shortcut runs to start and end a dictation:
/// `danywhere --toggle-transcription`, or, from an AppImage, which puts
/// nothing on the path, its file's path in single quotes (a quote in it as
/// `'\''`), which the desktops' command lines read as a shell does.
pub fn desktop_command(appimage: Option<&str>) -> String {
    match appimage.filter(|path| !path.trim().is_empty()) {
        None => "danywhere --toggle-transcription".to_string(),
        Some(path) => format!("'{}' --toggle-transcription", path.replace('\'', "'\\''")),
    }
}

/// Why a press of `combination`, practised as `binding_id`, doesn't reach
/// DanyWhere on this computer; `None` where nothing known keeps it away.
/// One reason only, the one that helps first: the desktop's on Wayland
/// (other keys wouldn't help), then the keys', then Secure Input.
pub fn reason(
    binding_id: &str,
    combination: &str,
    facts: &KeyTestFacts,
    system: &dyn KeysTaken,
) -> Option<KeyTestReason> {
    if facts.implementation == KeyboardImplementation::None {
        return None;
    }
    if facts.platform == KeyPlatform::Linux
        && facts.wayland
        && facts.implementation == KeyboardImplementation::Tauri
    {
        return Some(KeyTestReason {
            unheard: Unheard::Desktop {
                command: desktop_command(facts.appimage.as_deref()),
            },
            before_press: true,
        });
    }
    if let Some(problem) = key_choice::problem(
        binding_id,
        combination,
        facts.platform,
        facts.implementation,
        system,
    ) {
        return Some(KeyTestReason {
            unheard: Unheard::Keys { problem },
            before_press: matches!(
                problem,
                KeyChoiceProblem::TakenElsewhere | KeyChoiceProblem::CannotBeRegistered
            ),
        });
    }
    match (&facts.secure_input, facts.platform) {
        (Some(holder), KeyPlatform::Macos) => Some(KeyTestReason {
            unheard: Unheard::SecureInput {
                holder: holder.clone(),
            },
            before_press: false,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use KeyChoiceProblem::*;
    use KeyPlatform::{Linux, Macos, Windows};
    use KeyboardImplementation::{HandyKeys, Tauri};

    const START: &str = "start_key:start";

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

    fn facts(platform: KeyPlatform, implementation: KeyboardImplementation) -> KeyTestFacts {
        KeyTestFacts {
            platform,
            implementation,
            wayland: false,
            secure_input: None,
            appimage: None,
        }
    }

    #[test]
    fn the_desktop_s_command_names_the_appimage_where_danywhere_runs_from_one() {
        assert_eq!(desktop_command(None), "danywhere --toggle-transcription");
        assert_eq!(
            desktop_command(Some("")),
            "danywhere --toggle-transcription"
        );
        assert_eq!(
            desktop_command(Some("/home/sayuri/Apps/DanyWhere 0.10.AppImage")),
            "'/home/sayuri/Apps/DanyWhere 0.10.AppImage' --toggle-transcription"
        );
        assert_eq!(
            desktop_command(Some("/home/o'brien/DanyWhere.AppImage")),
            "'/home/o'\\''brien/DanyWhere.AppImage' --toggle-transcription"
        );
        let system = FakeSystem::default();
        let appimage = KeyTestFacts {
            wayland: true,
            appimage: Some("/opt/DanyWhere.AppImage".to_string()),
            ..facts(Linux, Tauri)
        };
        assert_eq!(
            reason(START, "ctrl+alt+space", &appimage, &system),
            Some(KeyTestReason {
                unheard: Unheard::Desktop {
                    command: "'/opt/DanyWhere.AppImage' --toggle-transcription".to_string()
                },
                before_press: true,
            })
        );
    }

    fn keys(problem: KeyChoiceProblem, before_press: bool) -> Option<KeyTestReason> {
        Some(KeyTestReason {
            unheard: Unheard::Keys { problem },
            before_press,
        })
    }

    #[test]
    fn keys_that_work_have_no_reason() {
        let system = FakeSystem::default();
        for (platform, implementation) in [
            (Macos, HandyKeys),
            (Macos, Tauri),
            (Windows, HandyKeys),
            (Linux, Tauri),
            (Linux, HandyKeys),
        ] {
            assert_eq!(
                reason(
                    START,
                    "ctrl+alt+space",
                    &facts(platform, implementation),
                    &system
                ),
                None,
                "{platform:?} {implementation:?}"
            );
        }
    }

    #[test]
    fn the_keys_reasons_are_key_choice_s_and_said_after_a_press() {
        let system = FakeSystem::default();
        assert_eq!(
            reason(START, "f8", &facts(Windows, HandyKeys), &system),
            keys(NeedsModifierHere, false)
        );
        assert_eq!(
            reason(START, "f8", &facts(Linux, Tauri), &system),
            keys(NeedsModifierOnSystemShortcuts, false)
        );
        assert_eq!(
            reason(START, "ctrl+fn+space", &facts(Windows, HandyKeys), &system),
            keys(FnNotReported, false)
        );
        assert_eq!(
            reason(START, "f8", &facts(Macos, HandyKeys), &system),
            None,
            "macOS with Accessibility takes a key without a modifier"
        );
    }

    #[test]
    fn keys_another_program_has_are_said_before_the_first_press() {
        let system = FakeSystem {
            taken: vec!["ctrl+alt+space"],
            ..Default::default()
        };
        assert_eq!(
            reason(START, "ctrl+alt+space", &facts(Linux, Tauri), &system),
            keys(TakenElsewhere, true)
        );
        // Windows hears the keys before any other program: nothing asked.
        assert_eq!(
            reason(START, "ctrl+alt+space", &facts(Windows, HandyKeys), &system),
            None
        );
    }

    #[test]
    fn wayland_with_the_system_s_shortcuts_is_the_desktop_s_before_any_press() {
        let system = FakeSystem {
            taken: vec!["f8"],
            ..Default::default()
        };
        let wayland = KeyTestFacts {
            wayland: true,
            ..facts(Linux, Tauri)
        };
        let desktop = Some(KeyTestReason {
            unheard: Unheard::Desktop {
                command: "danywhere --toggle-transcription".to_string(),
            },
            before_press: true,
        });
        assert_eq!(reason(START, "ctrl+alt+space", &wayland, &system), desktop);
        // Other keys wouldn't help: the desktop's reason comes first, and
        // the system isn't asked.
        assert_eq!(reason(START, "f8", &wayland, &system), desktop);
        assert!(system.asked.borrow().is_empty());
    }

    #[test]
    fn wayland_where_danywhere_reads_the_keyboard_itself_is_no_reason() {
        let system = FakeSystem::default();
        let wayland = KeyTestFacts {
            wayland: true,
            ..facts(Linux, HandyKeys)
        };
        assert_eq!(reason(START, "ctrl+alt+space", &wayland, &system), None);
    }

    #[test]
    fn wayland_counts_only_on_linux() {
        let system = FakeSystem::default();
        for platform in [Macos, Windows] {
            let odd = KeyTestFacts {
                wayland: true,
                ..facts(platform, Tauri)
            };
            assert_eq!(reason(START, "ctrl+alt+space", &odd, &system), None);
        }
    }

    #[test]
    fn secure_input_is_said_after_a_press_and_names_its_holder() {
        let system = FakeSystem::default();
        let locked = KeyTestFacts {
            secure_input: Some(Some("Terminal".to_string())),
            ..facts(Macos, HandyKeys)
        };
        assert_eq!(
            reason(START, "ctrl+space", &locked, &system),
            Some(KeyTestReason {
                unheard: Unheard::SecureInput {
                    holder: Some("Terminal".to_string())
                },
                before_press: false,
            })
        );
        let nameless = KeyTestFacts {
            secure_input: Some(None),
            ..facts(Macos, HandyKeys)
        };
        assert_eq!(
            reason(START, "ctrl+space", &nameless, &system).map(|r| r.unheard),
            Some(Unheard::SecureInput { holder: None })
        );
    }

    #[test]
    fn the_keys_reason_comes_before_secure_input() {
        // Other keys help for good; Secure Input goes away by itself.
        let system = FakeSystem::default();
        let locked = KeyTestFacts {
            secure_input: Some(None),
            ..facts(Macos, Tauri)
        };
        assert_eq!(
            reason(START, "f8", &locked, &system),
            keys(NeedsModifierOnSystemShortcuts, false)
        );
    }

    #[test]
    fn secure_input_counts_only_on_macos() {
        let system = FakeSystem::default();
        let odd = KeyTestFacts {
            secure_input: Some(None),
            ..facts(Windows, HandyKeys)
        };
        assert_eq!(reason(START, "ctrl+space", &odd, &system), None);
    }

    #[test]
    fn without_built_in_shortcuts_there_is_nothing_to_hear() {
        let system = FakeSystem::default();
        let none = KeyTestFacts {
            wayland: true,
            ..facts(Linux, KeyboardImplementation::None)
        };
        assert_eq!(reason(START, "f8", &none, &system), None);
    }
}
