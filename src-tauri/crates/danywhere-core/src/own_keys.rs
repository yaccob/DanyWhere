//! The key presses DanyWhere sends itself, after a dictation's text (an end
//! shortcut's "Then a key press", Handy's "Auto Submit"), that have not
//! come back yet. A key DanyWhere sends goes through the system like the
//! person's, so a shortcut that has its combination hears it too: an end
//! shortcut on Enter would end the next recording with the Enter of the
//! dictation before it, a cancel shortcut on Tab would cancel it. The
//! shortcut handler asks [`OwnKeys::is_own`] about every edge first and
//! drops those that are DanyWhere's own.
//!
//! A press is DanyWhere's own by what was sent, not by when it arrives:
//! each key sent ([`OwnKeys::sending`]) lets exactly one press of a
//! shortcut whose combination it is pass as DanyWhere's, the oldest first;
//! any other press, and any press beyond those sent, is the person's. So
//! the person's Enter right after DanyWhere's still ends the recording.
//!
//! What ends the waiting for a key sent:
//! - it came back as the press of a shortcut, which it then was;
//! - [`RETURN_WITHIN`] passed since it went out: then nothing listened for
//!   it (no shortcut had its combination, as while no recording runs), or
//!   the system dropped it (a window of an administrator on Windows), and
//!   the person's next press of that combination is the person's.
//!
//! The release of a press that was DanyWhere's own is its own too, and so
//! is a held-down report in between; nothing else about a release.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::append_text::{AppendKey, KeyPlatform};
use crate::key_combo::{Hotkey, Key, Modifiers};
use crate::settings::KeyboardImplementation;

/// How long after it went out a key DanyWhere sent may still come back as
/// a shortcut's press. A shortcut hears a key within milliseconds; this
/// leaves room for a busy computer, and ends the waiting for a key that
/// never comes back.
pub const RETURN_WITHIN: Duration = Duration::from_secs(1);

/// An edge of a shortcut as its backend reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The combination went down.
    Down,
    /// It is still down: a tap-through press became a hold.
    Held,
    /// It went up.
    Up,
}

/// The keys DanyWhere sent and has not seen come back (see the module).
/// One per app; a clone is the same ledger.
#[derive(Clone, Default)]
pub struct OwnKeys(Arc<Mutex<Ledger>>);

#[derive(Default)]
struct Ledger {
    /// Numbers the keys sent, so an [`Outgoing`] finds its own.
    next: u64,
    /// The keys sent and not come back, the oldest first.
    waiting: Vec<Waiting>,
    /// The combinations whose press came back as DanyWhere's own and
    /// whose release hasn't yet, with when the press came.
    down: Vec<(Hotkey, Instant)>,
}

struct Waiting {
    id: u64,
    sent: Hotkey,
    /// When it went out; `None` while it is still being sent.
    went_out: Option<Instant>,
}

impl Ledger {
    /// Forgets the keys that can't come back anymore at `at`.
    fn forget_before(&mut self, at: Instant) {
        let gone = |since: Instant| at.saturating_duration_since(since) > RETURN_WITHIN;
        self.waiting
            .retain(|waiting| !waiting.went_out.is_some_and(gone));
        self.down.retain(|(_, since)| !gone(*since));
    }
}

/// A key on its way out: it waits from [`OwnKeys::sending`] on, before it
/// goes out, so it can't come back before it is known. Dropped, it went
/// out then.
pub struct Outgoing {
    keys: OwnKeys,
    id: u64,
    settled: bool,
}

impl OwnKeys {
    pub fn new() -> Self {
        Self::default()
    }

    fn ledger(&self) -> std::sync::MutexGuard<'_, Ledger> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// DanyWhere is about to send `key`.
    pub fn sending(&self, key: AppendKey) -> Outgoing {
        let mut ledger = self.ledger();
        ledger.next += 1;
        let id = ledger.next;
        ledger.waiting.push(Waiting {
            id,
            sent: combination_of(key),
            went_out: None,
        });
        Outgoing {
            keys: self.clone(),
            id,
            settled: false,
        }
    }

    /// Whether `edge` of a shortcut with `combination` (as its backend
    /// names it) at `at` is a key DanyWhere sent itself.
    pub fn is_own(&self, combination: &str, edge: Edge, at: Instant) -> bool {
        let Ok(bound) = combination.parse::<Hotkey>() else {
            return false;
        };
        let mut ledger = self.ledger();
        ledger.forget_before(at);
        match edge {
            Edge::Down => {
                let Some(index) = ledger
                    .waiting
                    .iter()
                    .position(|waiting| heard_as(&bound, &waiting.sent))
                else {
                    return false;
                };
                ledger.waiting.remove(index);
                ledger.down.push((bound, at));
                true
            }
            Edge::Held => ledger.down.iter().any(|(down, _)| *down == bound),
            Edge::Up => match ledger.down.iter().position(|(down, _)| *down == bound) {
                Some(index) => {
                    ledger.down.remove(index);
                    true
                }
                None => false,
            },
        }
    }
}

impl Outgoing {
    /// The key went out at `at`.
    pub fn went_out(mut self, at: Instant) {
        self.settle(at);
    }

    fn settle(&mut self, at: Instant) {
        self.settled = true;
        let mut ledger = self.keys.ledger();
        // Not there when it came back while being sent.
        if let Some(waiting) = ledger
            .waiting
            .iter_mut()
            .find(|waiting| waiting.id == self.id)
        {
            waiting.went_out = Some(at);
        }
    }
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        if !self.settled {
            self.settle(Instant::now());
        }
    }
}

/// What the shortcut backend in use does with a key DanyWhere sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// A key with DanyWhere's mark passes every shortcut.
    Marked,
    /// The backend never sees a key DanyWhere sends.
    Unheard,
    /// A shortcut with its combination takes it from the application.
    Taken,
}

impl Reach {
    /// The reach of `implementation` on `platform`.
    pub fn of(_implementation: KeyboardImplementation, _platform: KeyPlatform) -> Self {
        Reach::Taken
    }
}

/// The system as a key DanyWhere sends meets it.
pub trait KeySender {
    /// Presses and releases `key`; `marked`, with the mark a backend of
    /// [`Reach::Marked`] lets pass.
    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String>;
    /// The window in front, if the system names one.
    fn front_window(&mut self) -> Option<String>;
}

/// What becomes of a key a shortcut of the recording took, once the
/// recording is over ([`OwnKeys::after_recording`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// It goes out now.
    Send(AppendKey),
    /// Another window is in front than the one it was sent to: it isn't
    /// sent.
    OtherWindow(AppendKey),
    /// The system names no window, so it can't be told the same: it isn't
    /// sent.
    WindowUnknown(AppendKey),
    /// It was taken longer ago than [`HELD_AT_MOST`]: it isn't sent.
    TooOld(AppendKey),
}

/// How long a key a shortcut of the recording took waits for the recording
/// to end before it is given up.
pub const HELD_AT_MOST: Duration = Duration::from_secs(15 * 60);

impl OwnKeys {
    /// Sends `keys` in their order, `gap` apart, the way `reach` lets them
    /// reach the application.
    pub fn send(
        &self,
        keys: &[AppendKey],
        _reach: Reach,
        sender: &mut dyn KeySender,
        gap: Duration,
    ) -> Result<(), String> {
        for (index, key) in keys.iter().enumerate() {
            if index > 0 {
                std::thread::sleep(gap);
            }
            let _outgoing = self.sending(*key);
            sender.press(*key, false)?;
        }
        Ok(())
    }

    /// [`OwnKeys::is_own`] for a shortcut registered only while a
    /// recording runs.
    pub fn is_own_in_recording(&self, combination: &str, edge: Edge, at: Instant) -> bool {
        self.is_own(combination, edge, at)
    }

    /// The keys a shortcut of the recording took, once it is over.
    pub fn after_recording(&self, _window_now: Option<&str>, _at: Instant) -> Vec<Held> {
        Vec::new()
    }
}

/// Whether a shortcut on `combination` hears DanyWhere's `key`.
pub fn heard_by(combination: &str, key: AppendKey) -> bool {
    combination
        .parse::<Hotkey>()
        .is_ok_and(|bound| heard_as(&bound, &combination_of(key)))
}

/// Whether a shortcut whose combination is `bound` hears the key press
/// `sent`: the same key, and the modifiers the shortcut asks for, no
/// others (handy-keys' rule, `Modifiers::matches`).
fn heard_as(bound: &Hotkey, sent: &Hotkey) -> bool {
    bound.key == sent.key && bound.modifiers.matches(sent.modifiers)
}

/// The combination DanyWhere's key press `key` is: Enigo presses the left
/// modifier.
pub fn combination_of(key: AppendKey) -> Hotkey {
    let modifiers = match key {
        AppendKey::Enter | AppendKey::Tab => Modifiers::empty(),
        AppendKey::ShiftEnter => Modifiers::SHIFT_LEFT,
        AppendKey::CmdEnter => Modifiers::CMD_LEFT,
        AppendKey::CtrlEnter => Modifiers::CTRL_LEFT,
    };
    let key = match key {
        AppendKey::Tab => Key::Tab,
        _ => Key::Return,
    };
    Hotkey {
        modifiers,
        key: Some(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Edge = Edge::Down;
    const UP: Edge = Edge::Up;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A ledger in which `key` went out at `at`.
    fn sent(key: AppendKey, at: Instant) -> OwnKeys {
        let own = OwnKeys::new();
        own.sending(key).went_out(at);
        own
    }

    #[test]
    fn a_key_sent_comes_back_once_and_its_next_press_is_the_persons() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        assert!(own.is_own("enter", DOWN, t0 + ms(5)), "DanyWhere's Enter");
        assert!(own.is_own("enter", UP, t0 + ms(6)), "and its release");
        assert!(
            !own.is_own("enter", DOWN, t0 + ms(40)),
            "the person's Enter"
        );
        assert!(!own.is_own("enter", UP, t0 + ms(120)), "and its release");
    }

    #[test]
    fn two_keys_sent_let_two_presses_pass_and_no_third() {
        let t0 = Instant::now();
        let own = OwnKeys::new();
        own.sending(AppendKey::Enter).went_out(t0);
        own.sending(AppendKey::Enter).went_out(t0 + ms(30));
        assert!(own.is_own("enter", DOWN, t0 + ms(31)));
        assert!(own.is_own("enter", UP, t0 + ms(31)));
        assert!(own.is_own("enter", DOWN, t0 + ms(32)));
        assert!(own.is_own("enter", UP, t0 + ms(32)));
        assert!(!own.is_own("enter", DOWN, t0 + ms(33)));
    }

    #[test]
    fn nothing_sent_nothing_is_own() {
        let own = OwnKeys::new();
        let now = Instant::now();
        assert!(!own.is_own("enter", DOWN, now));
        assert!(!own.is_own("enter", Edge::Held, now));
        assert!(!own.is_own("enter", UP, now));
    }

    #[test]
    fn each_key_comes_back_by_the_names_both_backends_give_it() {
        // handy-keys reports the stored combination, Tauri's plugin its
        // own accelerator ("shift+control+alt+super+<Code>").
        let names: [(AppendKey, &[&str]); 5] = [
            (AppendKey::Enter, &["enter", "return", "Enter"]),
            (AppendKey::Tab, &["tab", "Tab"]),
            (AppendKey::ShiftEnter, &["shift+enter", "shift+Enter"]),
            (
                AppendKey::CtrlEnter,
                &["ctrl+enter", "control+Enter", "ctrl_left+enter"],
            ),
            (
                AppendKey::CmdEnter,
                &["command+enter", "super+enter", "super+Enter", "cmd+return"],
            ),
        ];
        for (key, combinations) in names {
            for combination in combinations {
                let t0 = Instant::now();
                let own = sent(key, t0);
                assert!(
                    own.is_own(combination, DOWN, t0 + ms(2)),
                    "{key:?} as {combination}"
                );
            }
        }
    }

    #[test]
    fn a_key_sent_is_not_another_combination() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        for other in [
            "shift+enter",
            "ctrl+enter",
            "command+enter",
            "tab",
            "ctrl+space",
        ] {
            assert!(!own.is_own(other, DOWN, t0 + ms(2)), "{other}");
        }
        assert!(own.is_own("enter", DOWN, t0 + ms(3)), "still waiting");

        let own = sent(AppendKey::CtrlEnter, t0);
        assert!(!own.is_own("enter", DOWN, t0 + ms(2)));
        assert!(
            !own.is_own("ctrl_right+enter", DOWN, t0 + ms(2)),
            "Enigo's Control is the left one"
        );
        assert!(own.is_own("ctrl+enter", DOWN, t0 + ms(3)));
    }

    #[test]
    fn a_key_that_never_came_back_waits_no_longer_than_return_within() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        assert!(!own.is_own("enter", DOWN, t0 + RETURN_WITHIN + ms(1)));
        assert!(!own.is_own("enter", DOWN, t0 + RETURN_WITHIN + ms(2)));

        let own = sent(AppendKey::Enter, t0);
        assert!(own.is_own("enter", DOWN, t0 + RETURN_WITHIN));
    }

    #[test]
    fn a_key_still_going_out_waits_however_long_it_takes() {
        let t0 = Instant::now();
        let own = OwnKeys::new();
        let outgoing = own.sending(AppendKey::Tab);
        assert!(own.is_own("tab", DOWN, t0 + RETURN_WITHIN * 5));
        outgoing.went_out(t0 + RETURN_WITHIN * 5);
        assert!(!own.is_own("tab", DOWN, t0 + RETURN_WITHIN * 5));
    }

    #[test]
    fn a_key_dropped_on_its_way_out_went_out_then() {
        let own = OwnKeys::new();
        drop(own.sending(AppendKey::Enter));
        let now = Instant::now();
        assert!(own.is_own("enter", DOWN, now));
        let own = OwnKeys::new();
        drop(own.sending(AppendKey::Enter));
        assert!(!own.is_own("enter", DOWN, now + RETURN_WITHIN + ms(50)));
    }

    #[test]
    fn a_tap_through_report_of_an_own_press_is_own_to_its_release() {
        let t0 = Instant::now();
        let own = sent(AppendKey::ShiftEnter, t0);
        assert!(own.is_own("shift+enter", DOWN, t0 + ms(1)));
        assert!(own.is_own("shift+enter", Edge::Held, t0 + ms(2)));
        assert!(own.is_own("shift+enter", UP, t0 + ms(3)));
        assert!(!own.is_own("shift+enter", Edge::Held, t0 + ms(4)));
        assert!(!own.is_own("shift+enter", UP, t0 + ms(5)));
    }

    #[test]
    fn a_combination_no_backend_names_is_the_persons() {
        let t0 = Instant::now();
        let own = sent(AppendKey::Enter, t0);
        assert!(!own.is_own("", DOWN, t0));
        assert!(!own.is_own("enter+tab", DOWN, t0));
        assert!(own.is_own("enter", DOWN, t0));
    }

    #[test]
    fn clones_share_the_ledger() {
        let t0 = Instant::now();
        let own = OwnKeys::new();
        own.clone().sending(AppendKey::Enter).went_out(t0);
        assert!(own.clone().is_own("enter", DOWN, t0));
        assert!(!own.is_own("enter", DOWN, t0));
    }

    /// The system as the fake sees it: every key reaches the application
    /// unless a shortcut on its combination takes it.
    struct Fake {
        /// Combinations that take an unmarked key (`Reach::Taken`), or no
        /// key at all (`Reach::Marked` with a mark).
        taking: Vec<&'static str>,
        /// Whether a mark lets a key pass.
        mark_passes: bool,
        own: OwnKeys,
        window: Option<String>,
        app: Vec<AppendKey>,
        taken: Vec<AppendKey>,
    }

    impl Fake {
        fn new(own: &OwnKeys, taking: &[&'static str], mark_passes: bool) -> Self {
            Self {
                taking: taking.to_vec(),
                mark_passes,
                own: own.clone(),
                window: Some("editor 1".into()),
                app: Vec::new(),
                taken: Vec::new(),
            }
        }
    }

    impl KeySender for Fake {
        fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
            let taker = self
                .taking
                .iter()
                .find(|combination| heard_by(combination, key))
                .filter(|_| !(marked && self.mark_passes));
            match taker {
                Some(combination) => {
                    let now = Instant::now();
                    if !self.own.is_own_in_recording(combination, DOWN, now) {
                        self.taken.push(key);
                    }
                    self.own.is_own_in_recording(combination, UP, now);
                }
                None => self.app.push(key),
            }
            Ok(())
        }

        fn front_window(&mut self) -> Option<String> {
            self.window.clone()
        }
    }

    #[test]
    fn each_backend_has_its_reach_on_each_system() {
        use KeyPlatform::{Linux, Macos, Windows};
        use KeyboardImplementation::{HandyKeys, None as NoShortcuts, Tauri};
        let table = [
            (HandyKeys, Macos, Reach::Marked),
            (HandyKeys, Windows, Reach::Marked),
            (HandyKeys, Linux, Reach::Unheard),
            (Tauri, Macos, Reach::Taken),
            (Tauri, Windows, Reach::Taken),
            (Tauri, Linux, Reach::Taken),
            (NoShortcuts, Macos, Reach::Unheard),
            (NoShortcuts, Windows, Reach::Unheard),
            (NoShortcuts, Linux, Reach::Unheard),
        ];
        for (implementation, platform, reach) in table {
            assert_eq!(
                Reach::of(implementation, platform),
                reach,
                "{implementation:?} on {platform:?}"
            );
        }
    }

    #[test]
    fn a_marked_key_passes_and_nothing_waits_for_it() {
        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &["enter"], true);
        own.send(
            &[AppendKey::Enter],
            Reach::Marked,
            &mut fake,
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(fake.app, vec![AppendKey::Enter], "the application has it");
        assert!(
            !own.is_own("enter", DOWN, Instant::now()),
            "the person's Enter right after is the person's"
        );
    }

    #[test]
    fn an_unheard_key_waits_for_nothing() {
        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &[], true);
        own.send(
            &[AppendKey::Enter],
            Reach::Unheard,
            &mut fake,
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(fake.app, vec![AppendKey::Enter]);
        assert!(!own.is_own_in_recording("enter", DOWN, Instant::now()));
    }

    #[test]
    fn a_key_the_recording_took_goes_out_after_it_into_the_same_window() {
        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &["enter"], false);
        own.send(&[AppendKey::Enter], Reach::Taken, &mut fake, Duration::ZERO)
            .unwrap();
        assert_eq!(fake.app, vec![], "taken by the recording's shortcut");
        assert_eq!(fake.taken, vec![], "and nobody's press");
        assert_eq!(
            own.after_recording(Some("editor 1"), Instant::now()),
            vec![Held::Send(AppendKey::Enter)]
        );
        assert_eq!(
            own.after_recording(Some("editor 1"), Instant::now()),
            vec![],
            "once"
        );
    }

    #[test]
    fn a_key_the_recording_took_is_not_sent_elsewhere() {
        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &["enter", "tab"], false);
        own.send(
            &[AppendKey::Enter, AppendKey::Tab],
            Reach::Taken,
            &mut fake,
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(
            own.after_recording(Some("browser"), Instant::now()),
            vec![
                Held::OtherWindow(AppendKey::Enter),
                Held::OtherWindow(AppendKey::Tab)
            ]
        );

        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &["enter"], false);
        own.send(&[AppendKey::Enter], Reach::Taken, &mut fake, Duration::ZERO)
            .unwrap();
        assert_eq!(
            own.after_recording(None, Instant::now()),
            vec![Held::WindowUnknown(AppendKey::Enter)],
            "no window now"
        );

        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &["enter"], false);
        fake.window = None;
        own.send(&[AppendKey::Enter], Reach::Taken, &mut fake, Duration::ZERO)
            .unwrap();
        assert_eq!(
            own.after_recording(None, Instant::now()),
            vec![Held::WindowUnknown(AppendKey::Enter)],
            "no window then"
        );
    }

    #[test]
    fn a_key_the_recording_took_long_ago_is_given_up() {
        let own = OwnKeys::new();
        let mut fake = Fake::new(&own, &["enter"], false);
        own.send(&[AppendKey::Enter], Reach::Taken, &mut fake, Duration::ZERO)
            .unwrap();
        assert_eq!(
            own.after_recording(Some("editor 1"), Instant::now() + HELD_AT_MOST + ms(1)),
            vec![Held::TooOld(AppendKey::Enter)]
        );
    }

    #[test]
    fn a_key_another_shortcut_took_is_not_held() {
        // A shortcut registered also without a recording (a start shortcut
        // on Tab, say) took it: as before, it is dropped, and nothing waits.
        let own = sent(AppendKey::Tab, Instant::now());
        assert!(own.is_own("tab", DOWN, Instant::now()));
        assert_eq!(
            own.after_recording(Some("editor 1"), Instant::now()),
            vec![]
        );
    }

    #[test]
    fn heard_by_follows_the_shortcuts_rule() {
        assert!(heard_by("enter", AppendKey::Enter));
        assert!(heard_by("Enter", AppendKey::Enter));
        assert!(!heard_by("shift+enter", AppendKey::Enter));
        assert!(heard_by("shift+enter", AppendKey::ShiftEnter));
        assert!(!heard_by("ctrl+space", AppendKey::Enter));
        assert!(!heard_by("", AppendKey::Enter));
    }
}
