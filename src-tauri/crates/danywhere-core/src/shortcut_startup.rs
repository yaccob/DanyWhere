//! DanyWhere: whether the app registers its shortcuts by itself when it
//! starts (2026-12-06).
//!
//! Until then only the main window's page did: after its own check of the
//! setup and the permissions (`App.tsx`, `permissionGate.ts`) it called the
//! commands `initialize_enigo` and `initialize_shortcuts`. A page that never
//! got through its start script, in a window nobody sees when the app starts
//! hidden, left the app without shortcuts and without a notice. The app now
//! applies the page's rule itself ([`decide`]) and registers at its start
//! ([`register_at_start`]). The page's calls stay for onboarding and the
//! permission screens; once the shortcuts are registered they do nothing.
//!
//! Nothing here makes the system ask for a permission: the app registers
//! only after onboarding, where the user answered those questions, and a
//! [`PermissionProbe`] only reads what the system already decided.

use std::fmt;

use crate::accessibility_choice::AccessibilityChoice;
use crate::append_text::KeyPlatform;
use crate::settings::AppSettings;

/// What the system grants DanyWhere, read without ever showing a prompt.
pub trait PermissionProbe {
    /// macOS's answer on Accessibility. Asked on macOS only, and not when
    /// the user chose to go without it.
    fn accessibility_granted(&self) -> bool;
    /// Whether the system lets DanyWhere use the microphone: macOS allowed
    /// it, Windows' privacy settings don't deny it. Not asked on Linux,
    /// which has nothing to grant.
    fn microphone_granted(&self) -> bool;
}

/// What the app's start does about the shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartDecision {
    /// The app registers them now.
    Register,
    /// The app leaves them to the main window's page, which registers them
    /// once what is missing is there.
    LeaveToThePage(Missing),
}

/// What keeps the app from registering the shortcuts at its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// Onboarding isn't finished: the system must not be asked for anything
    /// before the user got there.
    Onboarding,
    /// macOS doesn't grant Accessibility, and the user didn't choose to go
    /// without it. Registering now would make handy-keys fail and the app
    /// fall back to Tauri's shortcuts for good (`shortcut::lifecycle`).
    Accessibility,
    /// The system doesn't let DanyWhere use the microphone.
    Microphone,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Missing::Onboarding => "onboarding isn't finished",
            Missing::Accessibility => "macOS doesn't grant Accessibility",
            Missing::Microphone => "the microphone isn't allowed",
        })
    }
}

/// Whether the app registers the shortcuts at its start: the rule the main
/// window's page applies before it does (`App.tsx` with
/// `permissionsSatisfied` of `permissionGate.ts`). Onboarding is finished,
/// and on macOS Accessibility is granted, or the user chose to go without
/// it, and the microphone is allowed; on Windows the microphone isn't
/// denied; Linux has nothing to grant.
///
/// `probe` is asked only for what the answer depends on, and not at all
/// before onboarding is finished.
pub fn decide(
    settings: &AppSettings,
    platform: KeyPlatform,
    probe: &dyn PermissionProbe,
) -> StartDecision {
    if !settings.onboarding_completed {
        return StartDecision::LeaveToThePage(Missing::Onboarding);
    }
    let needs_accessibility = platform == KeyPlatform::Macos
        && !AccessibilityChoice::of(settings).runs_without_accessibility();
    if needs_accessibility && !probe.accessibility_granted() {
        return StartDecision::LeaveToThePage(Missing::Accessibility);
    }
    let needs_microphone = platform != KeyPlatform::Linux;
    if needs_microphone && !probe.microphone_granted() {
        return StartDecision::LeaveToThePage(Missing::Microphone);
    }
    StartDecision::Register
}

/// What registering takes from the app. Both steps do nothing when what
/// they set up is there already, so the page's later calls change nothing.
pub trait ShortcutStartup {
    /// Prepares the simulated key presses (Enigo), which the page asks for
    /// together with the shortcuts.
    fn prepare_input(&self) -> Result<(), String>;
    /// Registers the shortcuts.
    fn register_shortcuts(&self) -> Result<(), String>;
}

/// The app's start: registers the shortcuts when [`decide`] says so, and
/// says in the log which way it went.
pub fn register_at_start(
    settings: &AppSettings,
    platform: KeyPlatform,
    probe: &dyn PermissionProbe,
    app: &dyn ShortcutStartup,
) -> StartDecision {
    let decision = decide(settings, platform, probe);
    match decision {
        StartDecision::Register => {
            log::info!(
                "Registering the shortcuts at the start: the setup is complete and the permissions are there"
            );
            // As the page does: one step failing doesn't keep the other
            // from running.
            if let Err(e) = app.prepare_input() {
                log::warn!("Preparing the simulated key presses at the start failed: {e}");
            }
            if let Err(e) = app.register_shortcuts() {
                log::warn!("Registering the shortcuts at the start failed: {e}");
            }
        }
        StartDecision::LeaveToThePage(missing) => log::info!(
            "Not registering the shortcuts at the start: {missing}; the main window's page registers them"
        ),
    }
    decision
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::accessibility_choice::testing::with_choice;
    use crate::settings::get_default_settings;

    const SYSTEMS: [KeyPlatform; 3] =
        [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

    /// The system's answers, and which of them were asked for.
    struct Probe {
        accessibility: bool,
        microphone: bool,
        asked: RefCell<Vec<&'static str>>,
    }

    impl Probe {
        fn granting(accessibility: bool, microphone: bool) -> Self {
            Self {
                accessibility,
                microphone,
                asked: RefCell::new(Vec::new()),
            }
        }

        fn everything() -> Self {
            Self::granting(true, true)
        }

        fn asked(&self) -> Vec<&'static str> {
            self.asked.borrow().clone()
        }
    }

    impl PermissionProbe for Probe {
        fn accessibility_granted(&self) -> bool {
            self.asked.borrow_mut().push("accessibility");
            self.accessibility
        }

        fn microphone_granted(&self) -> bool {
            self.asked.borrow_mut().push("microphone");
            self.microphone
        }
    }

    /// The app, recorded: what the start asked it to do.
    #[derive(Default)]
    struct App {
        calls: RefCell<Vec<&'static str>>,
        input_fails: bool,
    }

    impl App {
        fn calls(&self) -> Vec<&'static str> {
            self.calls.borrow().clone()
        }
    }

    impl ShortcutStartup for App {
        fn prepare_input(&self) -> Result<(), String> {
            self.calls.borrow_mut().push("prepare input");
            if self.input_fails {
                return Err("no input".to_string());
            }
            Ok(())
        }

        fn register_shortcuts(&self) -> Result<(), String> {
            self.calls.borrow_mut().push("register shortcuts");
            Ok(())
        }
    }

    /// Settings after onboarding, with the user's choice about Accessibility.
    fn set_up(skipped: bool) -> AppSettings {
        let mut settings = with_choice(get_default_settings(), skipped);
        settings.onboarding_completed = true;
        settings
    }

    #[test]
    fn a_new_installation_has_not_finished_onboarding() {
        assert!(!get_default_settings().onboarding_completed);
    }

    #[test]
    fn a_set_up_app_with_its_permissions_registers_at_the_start() {
        for system in SYSTEMS {
            let app = App::default();
            let decision = register_at_start(&set_up(false), system, &Probe::everything(), &app);
            assert_eq!(decision, StartDecision::Register, "{system:?}");
            assert_eq!(
                app.calls(),
                ["prepare input", "register shortcuts"],
                "{system:?}"
            );
        }
    }

    #[test]
    fn before_onboarding_is_finished_nothing_is_registered_and_the_system_is_not_asked() {
        for system in SYSTEMS {
            for skipped in [false, true] {
                let probe = Probe::everything();
                let app = App::default();
                let settings = with_choice(get_default_settings(), skipped);
                let decision = register_at_start(&settings, system, &probe, &app);
                assert_eq!(
                    decision,
                    StartDecision::LeaveToThePage(Missing::Onboarding),
                    "{system:?}, skipped {skipped}"
                );
                assert!(app.calls().is_empty(), "{system:?}, skipped {skipped}");
                assert!(probe.asked().is_empty(), "{system:?}, skipped {skipped}");
            }
        }
    }

    #[test]
    fn without_the_microphone_nothing_is_registered() {
        for system in [KeyPlatform::Macos, KeyPlatform::Windows] {
            let app = App::default();
            let decision =
                register_at_start(&set_up(false), system, &Probe::granting(true, false), &app);
            assert_eq!(
                decision,
                StartDecision::LeaveToThePage(Missing::Microphone),
                "{system:?}"
            );
            assert!(app.calls().is_empty(), "{system:?}");
        }
    }

    #[test]
    fn without_accessibility_macos_registers_nothing() {
        let app = App::default();
        let decision = register_at_start(
            &set_up(false),
            KeyPlatform::Macos,
            &Probe::granting(false, true),
            &app,
        );
        assert_eq!(
            decision,
            StartDecision::LeaveToThePage(Missing::Accessibility)
        );
        assert!(app.calls().is_empty());
    }

    #[test]
    fn the_choice_to_go_without_accessibility_registers_and_macos_is_not_asked_about_it() {
        let probe = Probe::granting(false, true);
        let app = App::default();
        let decision = register_at_start(&set_up(true), KeyPlatform::Macos, &probe, &app);
        assert_eq!(decision, StartDecision::Register);
        assert_eq!(probe.asked(), ["microphone"]);
        assert_eq!(app.calls(), ["prepare input", "register shortcuts"]);
    }

    #[test]
    fn the_choice_to_go_without_accessibility_still_needs_the_microphone() {
        let decision = decide(
            &set_up(true),
            KeyPlatform::Macos,
            &Probe::granting(true, false),
        );
        assert_eq!(decision, StartDecision::LeaveToThePage(Missing::Microphone));
    }

    #[test]
    fn windows_is_asked_about_the_microphone_only() {
        let probe = Probe::granting(false, true);
        assert_eq!(
            decide(&set_up(false), KeyPlatform::Windows, &probe),
            StartDecision::Register
        );
        assert_eq!(probe.asked(), ["microphone"]);
    }

    #[test]
    fn linux_has_nothing_to_grant_and_is_not_asked() {
        let probe = Probe::granting(false, false);
        assert_eq!(
            decide(&set_up(false), KeyPlatform::Linux, &probe),
            StartDecision::Register
        );
        assert!(probe.asked().is_empty());
    }

    /// `permissionsSatisfied` of the frontend (`permissionGate.ts`), written
    /// out.
    fn the_pages_rule(
        system: KeyPlatform,
        accessibility: bool,
        microphone: bool,
        skipped: bool,
    ) -> bool {
        match system {
            KeyPlatform::Macos => (accessibility || skipped) && microphone,
            KeyPlatform::Windows => microphone,
            KeyPlatform::Linux => true,
        }
    }

    #[test]
    fn after_onboarding_the_app_decides_as_the_page_does() {
        for system in SYSTEMS {
            for skipped in [false, true] {
                for accessibility in [false, true] {
                    for microphone in [false, true] {
                        let decision = decide(
                            &set_up(skipped),
                            system,
                            &Probe::granting(accessibility, microphone),
                        );
                        assert_eq!(
                            decision == StartDecision::Register,
                            the_pages_rule(system, accessibility, microphone, skipped),
                            "{system:?}, skipped {skipped}, accessibility {accessibility}, \
                             microphone {microphone}: {decision:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_failed_preparation_of_the_key_presses_still_registers_the_shortcuts() {
        let app = App {
            input_fails: true,
            ..App::default()
        };
        let decision = register_at_start(
            &set_up(false),
            KeyPlatform::Linux,
            &Probe::everything(),
            &app,
        );
        assert_eq!(decision, StartDecision::Register);
        assert_eq!(app.calls(), ["prepare input", "register shortcuts"]);
    }
}
