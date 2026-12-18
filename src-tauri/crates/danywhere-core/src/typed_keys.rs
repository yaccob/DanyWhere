//! DanyWhere: "Forward typed keys" (application setting `forward_typed_keys`,
//! on out of the box and switched on once at the update to it, schema 5 in
//! `settings::migrations`; ROADMAP section 6, point 25). While a dictation
//! records and is processed, the keys the user types go nowhere yet; once
//! its text is inserted, they follow it in the order typed.
//!
//! The rule is the user's (question 280, restated on 2026-12-11): every key
//! comes after the text in the order pressed, whatever the key and the
//! system, ⌘, ⌃ and the arrows included. Only DanyWhere's own keys (Escape
//! among them), a mouse click and a switch of the window in front act at
//! once; at a window switch what was held so far goes to the old window, and
//! the text arrives in the new one. Which keys switch the window is settled
//! per system ([`switch_keys`]).
//!
//! The keyboard library holds the keys (handy-keys' "sluice", macOS only so
//! far). This module decides when it holds, when it lets go and how the text
//! goes in around what it held; it never sees a key, only how many wait:
//!
//! - [`Keeper`]: holds from the visible start of a recording, keeps holding
//!   while the dictation runs and lets everything out once it is over;
//! - [`paste_around_typed`]: what was typed before the end key goes between
//!   the dictation's text and what the end key appends, the rest after;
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
    /// How many key events wait from before the dictation's end key.
    fn held_before_end(&self) -> usize;
    /// Lets out what was typed before the end key, to the application in
    /// front, in order, and returns once it went out.
    fn release_before_end(&self);
    /// A dictation's text begins to go in (its paste thread starts).
    fn delivery_begins(&self);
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

/// Pastes a dictation's `text` and what its end key appends around the keys
/// typed meanwhile: in one go when nothing waits from before the end key
/// (or nothing is held at all), else the text, then those keys, then the
/// end key's part (`paste_append`). What was typed after the end key goes
/// out later, when the delivery ends ([`TypedKeys::delivery_ends`]). The
/// end key's part gets the place the text went into (`window`, asked right
/// before the text), which its key presses go only to after a wait
/// (`own_keys`); in one go the paste takes it itself.
pub fn paste_around_typed<T, W>(
    typed: Option<&dyn TypedKeys>,
    text: String,
    append_text: &str,
    window: impl FnOnce() -> W,
    mut paste: impl FnMut(String, &str) -> Result<T, String>,
    paste_append: impl FnOnce(&str, W) -> Result<T, String>,
) -> Result<T, String> {
    let Some(typed) = typed.filter(|typed| typed.held_before_end() > 0) else {
        return paste(text, append_text);
    };
    let place = window();
    let pasted = paste(text, "")?;
    typed.release_before_end();
    if append_text.is_empty() {
        return Ok(pasted);
    }
    paste_append(append_text, place)
}

/// One paste thread's part in [`Keeper`]: begun when the thread is about to
/// start, ended when it is dropped, however the thread ends (or if it never
/// starts).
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
    /// The dictation ended here (its end key, the hold key let go, a stop
    /// from elsewhere): what comes later goes after the end key's part.
    Mark,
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

    /// The recording stopped; transcription follows (`Stopped`).
    pub fn on_stopped(&mut self) -> KeeperAction {
        if self.holding() {
            KeeperAction::Mark
        } else {
            KeeperAction::Nothing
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

    // --- The paste around what was typed ---

    /// Keys waiting in the library; what goes in is written to `log`,
    /// the pastes' and the library's steps alike.
    struct Waiting {
        before_end: usize,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Waiting {
        fn new(before_end: usize) -> Self {
            Self {
                before_end,
                log: Arc::new(Mutex::new(Vec::new())),
            }
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl TypedKeys for Waiting {
        fn held_before_end(&self) -> usize {
            self.before_end
        }
        fn release_before_end(&self) {
            self.log
                .lock()
                .unwrap()
                .push("typed before the end key".into());
        }
        fn delivery_begins(&self) {}
        fn delivery_ends(&self) {}
    }

    /// Runs [`paste_around_typed`] and returns what went in, in order.
    fn paste_with(typed: &Waiting, held: bool, append: &str) -> Vec<String> {
        let (log, log2, log3) = (
            Arc::clone(&typed.log),
            Arc::clone(&typed.log),
            Arc::clone(&typed.log),
        );
        let result = paste_around_typed(
            held.then_some(typed as &dyn TypedKeys),
            "Hallo Bernhard".to_string(),
            append,
            move || {
                log3.lock().unwrap().push("the place".to_string());
                "the chat"
            },
            move |text, append| {
                log.lock()
                    .unwrap()
                    .push(format!("paste {text:?} + {append:?}"));
                Ok(())
            },
            move |append, window| {
                log2.lock()
                    .unwrap()
                    .push(format!("append {append:?} into {window}"));
                Ok(())
            },
        );
        assert!(result.is_ok());
        typed.log()
    }

    #[test]
    fn without_held_keys_text_and_end_key_go_in_at_once() {
        let no_library = Waiting::new(2);
        assert_eq!(
            paste_with(&no_library, false, "\\n\\n"),
            vec![r#"paste "Hallo Bernhard" + "\\n\\n""#]
        );
        let none_before = Waiting::new(0);
        assert_eq!(
            paste_with(&none_before, true, "\\n\\n"),
            vec![r#"paste "Hallo Bernhard" + "\\n\\n""#]
        );
    }

    #[test]
    fn keys_typed_before_the_end_key_go_between_text_and_end_key() {
        // "Hallo Bernhard", "!" typed while speaking, then the paragraph key:
        // "Hallo Bernhard!" and then the paragraph, not the "!" after it.
        let typed = Waiting::new(2);
        assert_eq!(
            paste_with(&typed, true, "\\n\\n"),
            vec![
                "the place".to_string(),
                r#"paste "Hallo Bernhard" + """#.to_string(),
                "typed before the end key".to_string(),
                r#"append "\\n\\n" into the chat"#.to_string(),
            ],
            "the place is taken before the text goes in"
        );
    }

    #[test]
    fn a_failed_paste_keeps_the_typed_keys_for_the_end_of_the_delivery() {
        let typed = Waiting::new(2);
        let result = paste_around_typed(
            Some(&typed as &dyn TypedKeys),
            "Hallo".to_string(),
            "{Enter}",
            || (),
            |_, _| Err::<(), _>("no app in front".to_string()),
            |_, ()| panic!("nothing to append after a failed paste"),
        );
        assert!(result.is_err());
        assert!(typed.log().is_empty(), "they go out when the delivery ends");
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
        assert_eq!(k.on_stopped(), KeeperAction::Mark);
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
        k.on_stopped();
        k.on_delivery_begins();
        assert_eq!(k.on_delivery_ends(), KeeperAction::Nothing);
        assert_eq!(k.on_finished(), KeeperAction::ReleaseAll);
    }

    #[test]
    fn a_dictation_without_text_lets_go_when_it_finishes() {
        let t = Instant::now();
        let mut k = Keeper::default();
        k.on_started(t);
        k.on_stopped();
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
    fn stopping_or_finishing_without_holding_does_nothing() {
        let mut k = Keeper::default();
        assert_eq!(k.on_stopped(), KeeperAction::Nothing);
        assert_eq!(k.on_finished(), KeeperAction::Nothing);
        assert_eq!(k.on_delivery_ends(), KeeperAction::Nothing);
    }

    #[derive(Default)]
    struct Counted(Mutex<Vec<&'static str>>);

    impl TypedKeys for Counted {
        fn held_before_end(&self) -> usize {
            0
        }
        fn release_before_end(&self) {}
        fn delivery_begins(&self) {
            self.0.lock().unwrap().push("begins");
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
        assert_eq!(*typed.0.lock().unwrap(), vec!["begins", "ends"]);
        // Without the library nothing happens.
        drop(Delivering::begin(None));
    }

    #[test]
    fn the_library_refreshes_well_within_its_own_hold_time() {
        assert!(TICK * 3 <= HOLD_WITHOUT_WORD);
    }
}
