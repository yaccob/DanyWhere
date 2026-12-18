//! DanyWhere: "Forward typed keys" (application setting `forward_typed_keys`,
//! on out of the box and switched on once at the update to it, schema 5 in
//! `settings::migrations`; ROADMAP section 6, point 25). While a dictation
//! records and is processed, the keys the user types go nowhere yet; once
//! DanyWhere is done with it, its text and what the end or hold key appends
//! in, they follow in the order typed.
//!
//! The rule is the user's (question 280, restated on 2026-12-11): every key
//! comes after the text in the order pressed, whatever the key and the
//! system, ⌘, ⌃ and the arrows included. Only DanyWhere's own keys (Escape
//! among them), a mouse click and a switch of the window in front act at
//! once; at a window switch what was held so far goes to the old window, and
//! the text arrives in the new one. Which keys switch the window is settled
//! per system ([`switch_keys`]).
//!
//! Since 2026-12-18 (the user's words: "nach alledem") everything typed
//! comes after all of DanyWhere's work, whether typed before the end key or
//! after it, and whatever the end appends: characters, keys or both; so
//! however a dictation ends (an end key, a hold key let go, a start key's
//! second press, a command from outside), nothing splits the keys held.
//!
//! The keyboard library holds the keys (handy-keys' "sluice", macOS only so
//! far). This module decides when it holds and when it lets go; it never
//! sees a key, only how many wait:
//!
//! - [`Keeper`]: holds from the visible start of a recording, keeps holding
//!   while the dictation runs and lets everything out once it is over;
//! - [`Delivering`]: a paste thread's part, which lets go only once what it
//!   put in arrived ([`TypedKeys::wait_until_in`]);
//! - [`availability`]: where the setting can work at all;
//! - [`Forwarding`]: the [`Keeper`] with how many keys wait, which the
//!   overlay shows (`waiting`).

mod waiting;

pub use waiting::{keys_of, Ask, Forwarding, HeldEvents, ANSWER_WAIT, ASK_EVERY};

use std::time::{Duration, Instant};

use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation};

/// The keyboard library as this module needs it, for one dictation's text:
/// the app's side implements it on handy-keys' sluice.
pub trait TypedKeys: Send + Sync {
    /// A dictation's text begins to go in (its paste thread starts).
    fn delivery_begins(&self);
    /// The paste thread is done: returns once what it put in reached the
    /// application in front, the text and what the end appends, its keys
    /// included, so the keys held come after them. A paste returns once its
    /// keys are posted, except a receipt-sequenced one, which sends the
    /// appended keys later, once the application read the text; that is
    /// what this waits for, within a limit. Called before
    /// [`TypedKeys::delivery_ends`], on the paste thread.
    fn wait_until_in(&self);
    /// That text went in, or couldn't: what still waits goes out.
    fn delivery_ends(&self);
}

/// Whether "Forward typed keys" can work here, and why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    /// macOS without Accessibility: DanyWhere sees no key it doesn't own.
    NeedsAccessibility,
    /// Another keyboard implementation than handy-keys (Tauri's, or none).
    NeedsKeyboardLibrary,
    /// Not built for this system yet (Windows, Linux).
    NotYetOnThisSystem,
}

/// Where the setting can work: macOS with Accessibility and handy-keys.
pub fn availability(
    platform: KeyPlatform,
    keyboard: KeyboardImplementation,
    runs_without_accessibility: bool,
) -> Availability {
    match platform {
        // The sluice exists in handy-keys' macOS tap only. Windows' hook could
        // hold keys too, Linux only with "Read the keyboard directly"; neither
        // is built nor tried (sidecar note of 2026-12-15).
        KeyPlatform::Windows | KeyPlatform::Linux => Availability::NotYetOnThisSystem,
        KeyPlatform::Macos if runs_without_accessibility => Availability::NeedsAccessibility,
        KeyPlatform::Macos if keyboard != KeyboardImplementation::HandyKeys => {
            Availability::NeedsKeyboardLibrary
        }
        KeyPlatform::Macos => Availability::Available,
    }
}

/// Whether a dictation holds the keys typed meanwhile, by `settings` on
/// `platform`.
pub fn applies(settings: &AppSettings, platform: KeyPlatform) -> bool {
    settings.forward_typed_keys
        && availability(
            platform,
            settings.keyboard_implementation,
            crate::accessibility_choice::AccessibilityChoice::of(settings)
                .runs_without_accessibility(),
        ) == Availability::Available
}

/// The keys that switch the window in front on `platform`, as handy-keys
/// parses them: their press sends what is held to the window it was typed
/// in, then acts.
pub fn switch_keys(platform: KeyPlatform) -> &'static [&'static str] {
    match platform {
        // The app switcher, the next window of the app in front, and the
        // Spaces of Mission Control. A click, the Dock or a gesture switches
        // too: a click sends what is held first as well, the others are not
        // seen (the text then goes in where the user went, the keys after it).
        KeyPlatform::Macos => &[
            "Cmd+Tab",
            "Cmd+Shift+Tab",
            "Cmd+Grave",
            "Cmd+Shift+Grave",
            "Ctrl+Left",
            "Ctrl+Right",
            "Ctrl+Up",
            "Ctrl+Down",
        ],
        // Not used yet ([`availability`]); named so the rule reads the same
        // on every system once it is built there.
        KeyPlatform::Windows => &["Alt+Tab", "Alt+Shift+Tab", "Super+Tab", "Ctrl+Alt+Tab"],
        KeyPlatform::Linux => &["Alt+Tab", "Alt+Shift+Tab", "Super+Tab", "Alt+Grave"],
    }
}

/// One paste thread's part in [`Keeper`]: begun when the thread is about to
/// start, ended when it is dropped, however the thread ends (or if it never
/// starts), once what the thread put in arrived ([`TypedKeys::wait_until_in`]).
pub struct Delivering(Option<std::sync::Arc<dyn TypedKeys>>);

impl Delivering {
    pub fn begin(typed: Option<std::sync::Arc<dyn TypedKeys>>) -> Self {
        if let Some(typed) = &typed {
            typed.delivery_begins();
        }
        Self(typed)
    }
}

impl Drop for Delivering {
    fn drop(&mut self) {
        if let Some(typed) = &self.0 {
            typed.wait_until_in();
            typed.delivery_ends();
        }
    }
}

/// How long the keyboard library holds without hearing from DanyWhere: the
/// sluice's own hold time, which [`Keeper`] refreshes more often.
pub const HOLD_WITHOUT_WORD: Duration = Duration::from_secs(10);

/// How often [`Keeper::tick`] runs.
pub const TICK: Duration = Duration::from_secs(2);

/// How long one dictation may hold at most, however long it runs.
pub const MOST: Duration = Duration::from_secs(15 * 60);

/// What the app's side does to the keyboard library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeeperAction {
    Nothing,
    /// Start holding.
    Close,
    /// Still at work: keep holding.
    Refresh,
    /// Let everything out and stop holding.
    ReleaseAll,
}

/// When a dictation holds and lets go, from what the coordinator and the
/// flow report. Logic only; the app's side runs its actions.
#[derive(Debug, Default)]
pub struct Keeper {
    started: Option<Instant>,
    finished: bool,
    deliveries: usize,
}

impl Keeper {
    /// A recording began to show (the coordinator's phase `Started`). A
    /// dictation that starts while the last one's text still goes in keeps
    /// holding: what was typed meanwhile follows the new text (not tried).
    pub fn on_started(&mut self, now: Instant) -> KeeperAction {
        let was_holding = self.holding();
        self.started = Some(now);
        self.finished = false;
        if was_holding {
            KeeperAction::Nothing
        } else {
            KeeperAction::Close
        }
    }

    /// The recording was cancelled (`Cancelled`): no text will come, and
    /// what was typed goes where it was meant to go, now.
    pub fn on_cancelled(&mut self) -> KeeperAction {
        if !self.holding() {
            return KeeperAction::Nothing;
        }
        self.end()
    }

    /// The dictation's pipeline finished (the flow's `finished`), which
    /// may be before its paste thread is done.
    pub fn on_finished(&mut self) -> KeeperAction {
        if !self.holding() {
            return KeeperAction::Nothing;
        }
        self.finished = true;
        self.release_when_done()
    }

    /// A paste thread started.
    pub fn on_delivery_begins(&mut self) {
        self.deliveries += 1;
    }

    /// A paste thread ended.
    pub fn on_delivery_ends(&mut self) -> KeeperAction {
        if self.deliveries == 0 {
            return KeeperAction::Nothing;
        }
        self.deliveries -= 1;
        if self.started.is_none() {
            return KeeperAction::Nothing;
        }
        self.release_when_done()
    }

    /// The clock, every [`TICK`].
    pub fn tick(&mut self, now: Instant) -> KeeperAction {
        match self.started {
            Some(started) if self.holding() && now < started + MOST => KeeperAction::Refresh,
            _ => KeeperAction::Nothing,
        }
    }

    fn release_when_done(&mut self) -> KeeperAction {
        if self.finished && self.deliveries == 0 {
            self.end()
        } else {
            KeeperAction::Nothing
        }
    }

    fn end(&mut self) -> KeeperAction {
        self.started = None;
        self.finished = false;
        KeeperAction::ReleaseAll
    }

    /// Whether the keyboard library holds now.
    pub fn holding(&self) -> bool {
        self.started.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    // --- Where it can work ---

    #[test]
    fn only_macos_with_accessibility_and_handy_keys_can_hold_keys() {
        use Availability::*;
        use KeyboardImplementation::{HandyKeys, Tauri};
        assert_eq!(
            availability(KeyPlatform::Macos, HandyKeys, false),
            Available
        );
        assert_eq!(
            availability(KeyPlatform::Macos, HandyKeys, true),
            NeedsAccessibility
        );
        assert_eq!(
            availability(KeyPlatform::Macos, Tauri, false),
            NeedsKeyboardLibrary
        );
        assert_eq!(
            availability(KeyPlatform::Macos, KeyboardImplementation::None, false),
            NeedsKeyboardLibrary
        );
        for platform in [KeyPlatform::Windows, KeyPlatform::Linux] {
            for keyboard in [HandyKeys, Tauri] {
                assert_eq!(availability(platform, keyboard, false), NotYetOnThisSystem);
            }
        }
    }

    #[test]
    fn the_setting_applies_only_where_it_is_on_and_can_work() {
        let mut settings = crate::settings::get_default_settings();
        settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        settings.accessibility_skipped = false;
        assert!(settings.forward_typed_keys, "on out of the box");
        assert!(applies(&settings, KeyPlatform::Macos));
        settings.forward_typed_keys = false;
        assert!(!applies(&settings, KeyPlatform::Macos));
        settings.forward_typed_keys = true;
        assert!(!applies(&settings, KeyPlatform::Windows));
        assert!(!applies(&settings, KeyPlatform::Linux));
        settings.accessibility_skipped = true;
        assert!(!applies(&settings, KeyPlatform::Macos));
    }

    #[test]
    fn the_window_switches_of_macos_are_named() {
        let keys = switch_keys(KeyPlatform::Macos);
        for key in ["Cmd+Tab", "Cmd+Shift+Tab", "Cmd+Grave", "Cmd+Shift+Grave"] {
            assert!(keys.contains(&key), "{key} missing from {keys:?}");
        }
        // Mission Control's Spaces: the window in front changes.
        for key in ["Ctrl+Left", "Ctrl+Right", "Ctrl+Up", "Ctrl+Down"] {
            assert!(keys.contains(&key), "{key} missing from {keys:?}");
        }
    }

    // --- When it holds and lets go ---

    fn at(start: Instant, secs: u64) -> Instant {
        start + Duration::from_secs(secs)
    }

    #[test]
    fn a_dictation_holds_from_its_start_until_its_text_went_in() {
        let t = Instant::now();
        let mut k = Keeper::default();
        assert_eq!(k.tick(t), KeeperAction::Nothing, "nothing to hold yet");
        assert_eq!(k.on_started(t), KeeperAction::Close);
        assert!(k.holding());
        assert_eq!(k.tick(at(t, 2)), KeeperAction::Refresh, "recording");
        // The recording's end splits nothing: everything waits on.
        assert_eq!(k.tick(at(t, 4)), KeeperAction::Refresh, "transcribing");
        k.on_delivery_begins();
        assert_eq!(
            k.on_finished(),
            KeeperAction::Nothing,
            "the paste still runs"
        );
        assert_eq!(k.tick(at(t, 6)), KeeperAction::Refresh, "pasting");
        assert_eq!(k.on_delivery_ends(), KeeperAction::ReleaseAll);
        assert!(!k.holding());
        assert_eq!(k.tick(at(t, 8)), KeeperAction::Nothing);
    }

    #[test]
    fn a_paste_thread_that_ends_before_the_pipeline_lets_go_at_its_end() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t);
        k.on_delivery_begins();
        assert_eq!(k.on_delivery_ends(), KeeperAction::Nothing);
        assert_eq!(k.on_finished(), KeeperAction::ReleaseAll);
    }

    #[test]
    fn a_dictation_without_text_lets_go_when_it_finishes() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t);
        assert_eq!(k.on_finished(), KeeperAction::ReleaseAll);
        assert!(!k.holding());
    }

    #[test]
    fn a_cancel_lets_everything_out_at_once() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t);
        assert_eq!(k.on_cancelled(), KeeperAction::ReleaseAll);
        assert!(!k.holding());
        assert_eq!(
            k.on_cancelled(),
            KeeperAction::Nothing,
            "nothing held any more"
        );
    }

    #[test]
    fn a_dictation_never_holds_longer_than_the_most() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t);
        assert_eq!(
            k.tick(t + MOST - Duration::from_secs(1)),
            KeeperAction::Refresh
        );
        // From then on the library's own hold time lets go.
        assert_eq!(k.tick(t + MOST), KeeperAction::Nothing);
    }

    #[test]
    fn finishing_without_holding_does_nothing() {
        let mut k = Keeper::default();
        assert_eq!(k.on_finished(), KeeperAction::Nothing);
        assert_eq!(k.on_delivery_ends(), KeeperAction::Nothing);
    }

    #[derive(Default)]
    struct Counted(Mutex<Vec<&'static str>>);

    impl TypedKeys for Counted {
        fn delivery_begins(&self) {
            self.0.lock().unwrap().push("begins");
        }
        fn wait_until_in(&self) {
            self.0.lock().unwrap().push("in");
        }
        fn delivery_ends(&self) {
            self.0.lock().unwrap().push("ends");
        }
    }

    #[test]
    fn a_paste_thread_ends_its_delivery_however_it_ends() {
        let typed = Arc::new(Counted::default());
        let delivering = Delivering::begin(Some(typed.clone() as Arc<dyn TypedKeys>));
        assert_eq!(*typed.0.lock().unwrap(), vec!["begins"]);
        let thread = std::thread::spawn(move || {
            let _delivering = delivering;
            panic!("a paste that failed badly");
        });
        assert!(thread.join().is_err());
        // It waits for what went in before it lets the keys go.
        assert_eq!(*typed.0.lock().unwrap(), vec!["begins", "in", "ends"]);
        // Without the library nothing happens.
        drop(Delivering::begin(None));
    }

    #[test]
    fn the_library_refreshes_well_within_its_own_hold_time() {
        assert!(TICK * 3 <= HOLD_WITHOUT_WORD);
    }
}
