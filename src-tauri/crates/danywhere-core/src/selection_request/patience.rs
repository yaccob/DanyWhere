//! DanyWhere: how long a request for the selection waits for an application
//! that builds its accessibility tree only once somebody asks for it, on
//! every system.
//!
//! Browsers keep their accessibility tree switched off until an assistive
//! program asks: Chromium on macOS after `AXEnhancedUserInterface` (1.5 to
//! more than 1.8 s in the measurements of 2026-11-29 and 2026-12-16, the
//! first time only), WebKit on its first request for a page, and the same
//! browsers on Windows (UI Automation's first client) and on Linux (AT-SPI,
//! `org.a11y.Status.IsEnabled`). So the rule is the same for all three and
//! lives here, as values; the platform asks it ([`AskedApps`]) and does the
//! waiting.
//!
//! - **The tree:** an application without a focused element is asked for
//!   its tree and waited for up to [`TREE_WAIT`], while the overlay says
//!   that the selection is being read ([`SHOW_READING`]). One that gave no
//!   tree in a whole wait before is waited for [`TREE_WAIT_AFTER_NONE`]
//!   only, so an application that never builds one (VS Code, Electron
//!   without it) doesn't hold every press up.
//! - **An empty answer:** from an application not yet read in this run
//!   (its process), an empty selection may mean "not ready yet": it is asked
//!   again every [`POLL`] for up to [`EMPTY_AGAIN`]. One read before is
//!   believed at once, so "select text first" comes within half a second.
//! - **The whole request** ends at [`READ_LIMIT`], whatever the waits add
//!   up to, and stops at once when another application comes to the front
//!   (nothing of that one is read).
//!
//! Nothing here waits: the platform measures and pauses.

use std::time::Duration;

/// How long an application asked for its tree is waited for: Chrome's
/// first tree came after 1.8 s and more (2026-12-16), so twice that and
/// some.
pub const TREE_WAIT: Duration = Duration::from_millis(5000);
/// The same for an application that gave no tree in a whole wait before.
pub const TREE_WAIT_AFTER_NONE: Duration = Duration::from_millis(1000);
/// How long an empty answer of an application not read before is asked
/// again.
pub const EMPTY_AGAIN: Duration = Duration::from_millis(1000);
/// How often a wait looks again.
pub const POLL: Duration = Duration::from_millis(100);
/// The longest a request reads, all waits together; the call itself ends
/// at `super::ANSWER_LIMIT_MS`, which leaves room for the reading after it.
pub const READ_LIMIT: Duration = Duration::from_millis(6000);
/// A wait at least this long is said in the overlay as it begins.
pub const SHOW_READING: Duration = Duration::from_millis(500);

/// How many applications [`AskedApps`] keeps; the oldest goes first.
const KEPT: usize = 64;

/// What is known of an application's process from earlier requests in
/// this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// Never asked.
    New,
    /// Gave its tree when asked, and nothing was read from it yet.
    GaveTree,
    /// Gave no tree in a whole wait.
    GaveNoTree,
    /// Answered: with a text, or with an empty selection after it was
    /// asked again.
    Read,
}

/// The applications asked in this run, by process and identifier (a
/// process number taken over by another application counts as new).
#[derive(Debug, Default)]
pub struct AskedApps {
    apps: Vec<(i32, String, Known)>,
}

impl AskedApps {
    pub fn new() -> Self {
        Self::default()
    }

    /// What is known of the process `pid` of the application `id`.
    pub fn known(&self, pid: i32, id: &str) -> Known {
        self.apps
            .iter()
            .find(|(p, i, _)| *p == pid && i == id)
            .map_or(Known::New, |(_, _, known)| *known)
    }

    /// Notes what the process `pid` of `id` did now.
    pub fn note(&mut self, pid: i32, id: &str, known: Known) {
        self.apps.retain(|(p, i, _)| !(*p == pid && i == id));
        self.apps.push((pid, id.to_string(), known));
        if self.apps.len() > KEPT {
            self.apps.remove(0);
        }
    }
}

/// How long an application known as `known` is waited for after it was
/// asked for its tree.
pub fn tree_wait(known: Known) -> Duration {
    match known {
        Known::GaveNoTree => TREE_WAIT_AFTER_NONE,
        Known::New | Known::GaveTree | Known::Read => TREE_WAIT,
    }
}

/// How long an empty answer of an application known as `known` is asked
/// again; zero: it is believed.
pub fn empty_again(known: Known) -> Duration {
    match known {
        Known::Read => Duration::ZERO,
        Known::New | Known::GaveTree | Known::GaveNoTree => EMPTY_AGAIN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_application_gets_the_whole_waits() {
        let asked = AskedApps::new();
        let known = asked.known(9, "com.google.Chrome");
        assert_eq!(known, Known::New);
        assert_eq!(tree_wait(known), TREE_WAIT);
        assert_eq!(empty_again(known), EMPTY_AGAIN);
    }

    #[test]
    fn one_read_before_is_believed_at_once() {
        let mut asked = AskedApps::new();
        asked.note(7, "com.apple.Safari", Known::Read);
        assert_eq!(
            empty_again(asked.known(7, "com.apple.Safari")),
            Duration::ZERO
        );
        // Another process of the same application, or another application
        // in the same process number, is new.
        assert_eq!(asked.known(8, "com.apple.Safari"), Known::New);
        assert_eq!(asked.known(7, "com.apple.TextEdit"), Known::New);
    }

    #[test]
    fn one_that_gave_no_tree_holds_the_next_press_up_for_a_second_only() {
        let mut asked = AskedApps::new();
        asked.note(5, "com.microsoft.VSCode", Known::GaveNoTree);
        assert_eq!(
            tree_wait(asked.known(5, "com.microsoft.VSCode")),
            TREE_WAIT_AFTER_NONE
        );
        // Once it gives one, it is waited for again.
        asked.note(5, "com.microsoft.VSCode", Known::GaveTree);
        assert_eq!(tree_wait(asked.known(5, "com.microsoft.VSCode")), TREE_WAIT);
    }

    #[test]
    fn the_waits_fit_into_the_read_limit_and_the_call_into_the_answer_limit() {
        assert!(TREE_WAIT + EMPTY_AGAIN <= READ_LIMIT);
        assert!(READ_LIMIT < Duration::from_millis(super::super::ANSWER_LIMIT_MS));
        assert!(SHOW_READING < TREE_WAIT);
    }

    #[test]
    fn the_oldest_application_goes_when_too_many_are_kept() {
        let mut asked = AskedApps::new();
        for pid in 0..=KEPT as i32 {
            asked.note(pid, "app", Known::Read);
        }
        assert_eq!(asked.known(0, "app"), Known::New);
        assert_eq!(asked.known(KEPT as i32, "app"), Known::Read);
    }
}
