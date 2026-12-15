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
//! - its sending failed before it went out ([`Outgoing::not_sent`]);
//! - [`RETURN_WITHIN`] passed since it went out: then nothing listened for
//!   it (no shortcut had its combination, as while no recording runs), or
//!   the system dropped it (a window of an administrator on Windows), and
//!   the person's next press of that combination is the person's.
//!
//! The release of a press that was DanyWhere's own is its own too, and so
//! is a held-down report in between; nothing else about a release.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::append_text::AppendKey;
use crate::key_combo::{Hotkey, Key, Modifiers};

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
struct Ledger {}

/// A key on its way out: it waits from [`OwnKeys::sending`] on, before it
/// goes out, so it can't come back before it is known.
pub struct Outgoing {
    _keys: OwnKeys,
}

impl OwnKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// DanyWhere is about to send `key`.
    pub fn sending(&self, _key: AppendKey) -> Outgoing {
        Outgoing {
            _keys: self.clone(),
        }
    }

    /// Whether `edge` of a shortcut with `combination` (as its backend
    /// names it) at `at` is a key DanyWhere sent itself.
    pub fn is_own(&self, _combination: &str, _edge: Edge, _at: Instant) -> bool {
        false
    }
}

impl Outgoing {
    /// The key went out at `at`.
    pub fn went_out(self, _at: Instant) {}

    /// Sending it failed: it didn't go out.
    pub fn not_sent(self) {}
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
    fn a_key_whose_sending_failed_does_not_wait() {
        let own = OwnKeys::new();
        own.sending(AppendKey::Enter).not_sent();
        assert!(!own.is_own("enter", DOWN, Instant::now()));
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
}
