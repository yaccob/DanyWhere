//! DanyWhere: the bar over the pages of the main and the settings window
//! while another app holds the keys (macOS Secure Input): what it says, and
//! whether the person closed it.
//!
//! Some programs hold the keys for hours, and what doesn't get through
//! changes meanwhile: with each recording, with the circle and with the
//! profile. So closing it holds for what it had said until then, the
//! program and the keys, as long as the keys are held ([`Bar::close`]); it
//! comes back once it has something else to say. The app keeps the one
//! [`Bar`] for both windows, so closing it in one closes it in the other,
//! and a window opened later doesn't bring it back.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{written_once, KeyLock, GONE_HOLDER};
use crate::events::SecureInputStatus;

/// What the bar says.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct KeyLockBar {
    /// The process macOS names as the holder, also one that can't be asked
    /// to let go, unlike [`KeyLock::holder`].
    pub culprit: Option<String>,
    /// The keys that don't get through and the step that helps; without any
    /// key, only that no shortcut can be recorded.
    pub lock: KeyLock,
}

/// What the bar said, since the keys are held.
#[derive(Debug, Default, Clone)]
struct Said {
    holders: BTreeSet<String>,
    keys: BTreeSet<String>,
    /// That a shortcut couldn't be recorded.
    recorder: bool,
}

impl Said {
    fn covers(&self, other: &Said) -> bool {
        self.holders.is_superset(&other.holders)
            && self.keys.is_superset(&other.keys)
            && (self.recorder || !other.recorder)
    }
}

/// The bar, for every window.
#[derive(Debug, Default)]
pub struct Bar {
    said: Said,
    /// What it had said when it was closed last.
    closed: Said,
}

impl Bar {
    /// The Secure Input monitor's word: once the keys are free, the next
    /// time they are held says everything again.
    pub fn follow(&mut self, status: &SecureInputStatus) {
        if !status.sustained && !status.recorder_blocked {
            *self = Self::default();
        }
    }

    /// A shortcut couldn't be recorded: the refusal points at the bar, so it
    /// shows again, also where it was closed after one before.
    pub fn refused(&mut self) {
        self.closed.recorder = false;
    }

    /// What a window that asks shows now, `lock` being the keys that don't
    /// get through at `status`; none while every key does, or while it was
    /// closed and says nothing else. What it hands out counts as said.
    pub fn now(&mut self, status: &SecureInputStatus, lock: KeyLock) -> Option<KeyLockBar> {
        let now = Said {
            // No name, or one that ended, is no other program.
            holders: status
                .culprit_name
                .iter()
                .filter(|name| *name != GONE_HOLDER)
                .cloned()
                .collect(),
            keys: lock.keys().iter().map(|keys| written_once(keys)).collect(),
            recorder: status.recorder_blocked,
        };
        let stopped = status.sustained && !now.keys.is_empty();
        if !stopped && !now.recorder || self.closed.covers(&now) {
            return None;
        }
        self.said.holders.extend(now.holders);
        self.said.keys.extend(now.keys);
        self.said.recorder |= now.recorder;
        Some(KeyLockBar {
            culprit: status.culprit_name.clone(),
            lock,
        })
    }

    /// The person closed it.
    pub fn close(&mut self) {
        self.closed = self.said.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::super::remedy_for;
    use super::*;

    fn status(holder: Option<&str>) -> SecureInputStatus {
        SecureInputStatus {
            enabled: true,
            sustained: true,
            culprit_pid: None,
            culprit_name: holder.map(str::to_string),
            fallback_active: false,
            covered_bindings: Vec::new(),
            degraded_bindings: Vec::new(),
            uncovered_bindings: Vec::new(),
            recorder_blocked: false,
        }
    }

    fn lock(keys: &[&str]) -> KeyLock {
        KeyLock {
            holder: None,
            remedy: remedy_for(None),
            ends: Vec::new(),
            holds: Vec::new(),
            instructions: Vec::new(),
            others: keys.iter().map(|keys| keys.to_string()).collect(),
            end_with: None,
        }
    }

    /// Whether the bar shows with `keys` stopped by `holder`.
    fn shows(bar: &mut Bar, holder: Option<&str>, keys: &[&str]) -> bool {
        let status = status(holder);
        bar.follow(&status);
        bar.now(&status, lock(keys)).is_some()
    }

    const CHROME: Option<&str> = Some("Google Chrome");

    #[test]
    fn a_closed_bar_stays_closed_when_a_recording_takes_the_key_away_and_gives_it_back() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["t"]));
        assert!(shows(&mut bar, CHROME, &["t"]), "until it is closed");
        bar.close();
        assert!(!shows(&mut bar, CHROME, &["t"]));
        assert!(!shows(&mut bar, CHROME, &[]), "a recording");
        assert!(!shows(&mut bar, CHROME, &["t"]), "and its end");
    }

    #[test]
    fn a_key_not_named_before_brings_it_back() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["t"]));
        bar.close();
        assert!(shows(&mut bar, CHROME, &["t", "z"]));
        bar.close();
        for keys in [&["z"][..], &["t"], &["t", "z"]] {
            assert!(!shows(&mut bar, CHROME, keys), "{keys:?}");
        }
    }

    /// Named, gone and then closed over another key: named all the same.
    #[test]
    fn a_key_named_before_the_one_it_was_closed_over_does_not_bring_it_back() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["t"]));
        assert!(shows(&mut bar, CHROME, &["z"]));
        bar.close();
        assert!(!shows(&mut bar, CHROME, &["t"]));
    }

    #[test]
    fn another_program_brings_it_back_and_an_unnamed_one_does_not() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["t"]));
        bar.close();
        assert!(!shows(&mut bar, None, &["t"]));
        assert!(!shows(&mut bar, Some(GONE_HOLDER), &["t"]));
        assert!(shows(&mut bar, Some("Terminal"), &["t"]));
        bar.close();
        assert!(!shows(&mut bar, CHROME, &["t"]), "both were told");
    }

    #[test]
    fn a_program_named_only_later_is_news() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, None, &["t"]));
        bar.close();
        assert!(shows(&mut bar, CHROME, &["t"]));
    }

    #[test]
    fn once_the_keys_were_free_it_says_everything_again() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["t"]));
        bar.close();
        let mut free = status(None);
        (free.enabled, free.sustained) = (false, false);
        bar.follow(&free);
        assert_eq!(bar.now(&free, lock(&[])), None);
        assert!(shows(&mut bar, CHROME, &["t"]));
    }

    /// The field that records a shortcut refuses, and points at the bar.
    #[test]
    fn a_refused_recording_of_a_shortcut_shows_it_once_more() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["t"]));
        bar.close();
        let mut refused = status(CHROME);
        refused.recorder_blocked = true;
        bar.follow(&refused);
        assert!(bar.now(&refused, lock(&["t"])).is_some());
        bar.close();
        assert_eq!(bar.now(&refused, lock(&[])), None, "a recording");
        // Before the keys count as held for good, too.
        refused.sustained = false;
        bar.follow(&refused);
        assert_eq!(bar.now(&refused, lock(&[])), None);
        assert!(Bar::default().now(&refused, lock(&[])).is_some());
    }

    /// Each refusal points at the bar, also one after it was closed.
    #[test]
    fn a_second_refused_recording_of_a_shortcut_shows_it_again() {
        let mut bar = Bar::default();
        let mut refused = status(CHROME);
        refused.recorder_blocked = true;
        for keys in [&["t"][..], &[]] {
            bar.refused();
            assert!(bar.now(&refused, lock(keys)).is_some(), "{keys:?}");
            bar.close();
            assert_eq!(bar.now(&refused, lock(keys)), None, "{keys:?}");
        }
    }

    /// Two profiles may write one combination in two ways (a file from
    /// another system says "alt").
    #[test]
    fn a_key_written_in_another_way_is_no_other_key() {
        let mut bar = Bar::default();
        assert!(shows(&mut bar, CHROME, &["option+shift+t", "fn+v"]));
        bar.close();
        assert!(!shows(&mut bar, CHROME, &["shift+alt+t"]));
        assert!(!shows(&mut bar, CHROME, &["Fn+V"]));
        assert!(shows(&mut bar, CHROME, &["option_left+shift+t"]));
    }
}
