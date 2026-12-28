//! The facts about the system the settings' defaults and migrations
//! depend on, handed over once by the app at its start.

use super::*;

/// What the settings' defaults take from the system and the app: its locale
/// (a new installation's app language and the names of its factory end
/// shortcuts), its preferred languages (the Chinese script, the spoken
/// languages guessed for an older installation), the platform (the defaults
/// that differ by system), which on-device post-processing it offers and the
/// app's version. The app works them out once at its start and hands them
/// over ([`set_system_facts`]), so that the settings ask no OS and know no
/// engine themselves (layer rework, steps 1a and S1). Unset, as in tests: no
/// locale (so English), no languages, this build's platform and computer, no
/// on-device post-processing and this crate's version.
#[derive(Debug, Clone, Default)]
pub struct SystemFacts {
    /// The OS's locale, e.g. `de_AT` or `de-AT`.
    pub locale: Option<String>,
    /// The OS's preferred languages, most preferred first, as BCP-47 tags.
    pub languages: Vec<String>,
    /// The system DanyWhere runs on; `None`: this build's
    /// ([`KeyPlatform::current`]).
    pub platform: Option<KeyPlatform>,
    /// Whether Apple Intelligence is offered for post-processing (Macs with
    /// Apple silicon).
    pub apple_intelligence: bool,
    /// The model the setup suggests for DanyWhere's own model on this
    /// computer, when it is offered here (`local_llm`); `None`: not offered.
    pub local_model: Option<String>,
    /// The app's version, which a new installation has seen the "What's New"
    /// of; `None`: this crate's version.
    pub app_version: Option<String>,
    /// Linux: whether the recording overlay shows through the compositor's
    /// layer shell, as the app found at its start. There the overlay leaves
    /// the keyboard focus where it is; without it the overlay is an ordinary
    /// window. Unset: not found. The other systems don't read it.
    pub overlay_layer_shell: bool,
    /// Whether "Add to Context" can read a selection on this system;
    /// `None`: as [`crate::selection_request::reads_on_request`] says for
    /// the platform. Linux sets it at the start from the session: whether
    /// its compositor offers the primary selection to read (not GNOME's
    /// Wayland). Tests set it to play a later version.
    pub selection_on_request: Option<bool>,
}

impl SystemFacts {
    /// The platform whose defaults apply.
    pub fn platform(&self) -> KeyPlatform {
        self.platform.unwrap_or(KeyPlatform::current())
    }

    /// Whether a selection can be read on request here, which decides
    /// where the factory combination of "Add to Context" goes
    /// (`context_keys`).
    pub fn reads_selection(&self) -> bool {
        self.selection_on_request
            .unwrap_or_else(|| crate::selection_request::reads_on_request(self.platform()))
    }
}

pub(super) static SYSTEM_FACTS: std::sync::OnceLock<SystemFacts> = std::sync::OnceLock::new();

/// Hands the [`SystemFacts`] to the settings, once, at the app's start
/// before the settings are first read.
pub fn set_system_facts(facts: SystemFacts) {
    if SYSTEM_FACTS.set(facts).is_err() {
        warn!("The system's facts were handed over twice; keeping the first");
    }
}

/// The system DanyWhere runs on, as the app's facts name it; without facts
/// (tests) this build's.
pub fn system_platform() -> KeyPlatform {
    system_facts().platform()
}

/// Whether a selection can be read on request on the system DanyWhere runs
/// on ([`SystemFacts::reads_selection`]).
pub fn system_reads_selection() -> bool {
    system_facts().reads_selection()
}

pub(super) fn system_facts() -> &'static SystemFacts {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(facts) = testing::on_this_thread() {
        return facts;
    }
    static UNSET: SystemFacts = SystemFacts {
        locale: None,
        languages: Vec::new(),
        platform: None,
        apple_intelligence: false,
        local_model: None,
        app_version: None,
        overlay_layer_shell: false,
        selection_on_request: None,
    };
    SYSTEM_FACTS.get().unwrap_or(&UNSET)
}

/// Another system for one test: the way the app changes the settings
/// (`settings::update`) asks here which one it runs on.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::cell::Cell;

    use super::{KeyPlatform, SystemFacts};

    thread_local!(static ON: Cell<Option<&'static SystemFacts>> = const { Cell::new(None) });

    pub(super) fn on_this_thread() -> Option<&'static SystemFacts> {
        ON.get()
    }

    /// Runs `check` on this thread as it is on `platform`, whichever system
    /// the test runs on.
    pub fn on_system<T>(platform: KeyPlatform, check: impl FnOnce() -> T) -> T {
        const fn facts(platform: KeyPlatform) -> SystemFacts {
            SystemFacts {
                locale: None,
                languages: Vec::new(),
                platform: Some(platform),
                apple_intelligence: false,
                local_model: None,
                app_version: None,
                overlay_layer_shell: false,
                selection_on_request: None,
            }
        }
        static MACOS: SystemFacts = facts(KeyPlatform::Macos);
        static WINDOWS: SystemFacts = facts(KeyPlatform::Windows);
        static LINUX: SystemFacts = facts(KeyPlatform::Linux);
        // As before after a test that panics, too.
        struct Back(Option<&'static SystemFacts>);
        impl Drop for Back {
            fn drop(&mut self) {
                ON.set(self.0);
            }
        }
        let _back = Back(ON.replace(Some(match platform {
            KeyPlatform::Macos => &MACOS,
            KeyPlatform::Windows => &WINDOWS,
            KeyPlatform::Linux => &LINUX,
        })));
        check()
    }
}
