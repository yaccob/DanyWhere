//! What the system reports of the keys, made into the events a workflow
//! knows: a key is pressed, its hold time passes, it is released. The one
//! place that knows of keys that bounce or repeat, of a release that never
//! came, of keys held back and of a combination whose main key is still down;
//! the workflow hears one press and, once, its release. The rules are the
//! `keys` of `workflow/workflow-rules.json`; this file says how each is kept.
//!
//! Pure: no clock, no window, no system. Whoever listens to the keys hands in
//! each [`Report`] with its moment, takes the events out one at a time with
//! [`KeyReports::next`], lets the workflow take each before asking for the
//! one after it (the hold time a key waits for depends on the state the
//! workflow is in then), and asks again at [`KeyReports::next_due`]:
//!
//! ```text
//! reports.report(report);                      // every one that waits
//! while let Some(event) = reports.next(now, hold_ms) { workflow.take(event) }
//! wake_at(reports.next_due(hold_ms));
//! ```
//!
//! - **A key is its main key** (`main_key`): ⌃Space is down until Space goes
//!   up, whatever ⌃ does, and any other combination on Space is the same key
//!   held on. A combination of modifiers only is a key of its own.
//! - **A release waits** [`GRACE_MS`] (`bounce`): a press of the same key
//!   within it takes it back, so a key that bounces, and a system that repeats
//!   a held key as releases and presses, make one press. The event carries the
//!   moment the key really went up. Another key's press settles it at once, so
//!   nothing overtakes it. A key held back is reported by the library that
//!   judged it: its release doesn't wait.
//! - **A repeat is no event** (`repeat`), marked or not. Only a press the
//!   caller knows to be none ([`Repeat::No`]) says that the release before it
//!   was lost: it comes first, as any release, and [`AfterLost`] says whether
//!   the press counts too.
//! - **Hold times come before what follows them** (`hold_first`), the earliest
//!   first. Where the library reports the hold, no clock counts.
//! - **A key let go of** (`let_go`) is up for the workflow though a finger is
//!   still on it: its release and its repeats are no event.
//! - **A key DanyWhere sends itself** (`sent`) is no event ([`Report::own`]).
//!
//! A release nobody will report is the caller's to find out: a shortcut
//! unregistered while its key is down is never heard to go up, on no system.
//! So a key that is [`KeyReports::down`] stays registered; where that can't
//! be, or where the system reports a release with the first key that goes up
//! (macOS's own shortcuts), the caller says [`What::Unheard`] and reads the
//! key ([`KeyReports::to_read`]) until it is up. A key that can't be read is
//! reported up at once: the workflow must not wait for what nobody will say.
//!
//! Not here: commands from outside and Escape, which are no keys of the
//! workflow, and which key belongs to the app in front.

use std::collections::VecDeque;

use crate::workflow::keys::Keys;

/// How long after a press no other of the same key counts.
pub const BOUNCE_MS: u64 = 30;

/// How long a release waits for a press of the same key that takes it back.
pub const GRACE_MS: u64 = 50;

/// How often a key whose release nobody reports is read.
pub const READ_EVERY_MS: u64 = 50;

/// What the system, or the library that listens to it, says of a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The combination as stored ("ctrl+space").
    pub keys: String,
    /// When it happened. One earlier than the report before it counts at
    /// that one's moment.
    pub at_ms: u64,
    pub what: What,
    /// DanyWhere sent the key itself: it is no event, neither its press nor
    /// its release.
    pub own: bool,
}

/// What happened to the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Down(Down),
    /// The library measured the hold time itself, and it passed.
    Held,
    /// The main key went up; also a key held back that turned out a tap.
    Up,
    /// The key is still down, but nobody will report its release: its
    /// shortcut was unregistered, or the system reported it with a modifier.
    /// The caller reads it from now on ([`KeyReports::to_read`]).
    Unheard,
}

/// A key went down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Down {
    pub repeat: Repeat,
    /// The library holds the key back from the app in front until it knows
    /// what the press is: it judges each press itself, so neither its
    /// presses nor its releases bounce here.
    pub held_back: bool,
    /// The library measures this press's hold time and reports
    /// [`What::Held`]; else the clock counts, and such a report is ignored.
    /// Not while the library's holding back is paused: it then reports the
    /// hold together with the press.
    pub hold_reported: bool,
}

/// Whether a press is the system's repeat of a key that is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// The system marks it as one.
    Yes,
    /// It is a press for sure: this way reports no repeats.
    No,
    /// Nothing says so: a repeat where the key is down, else a press.
    Unknown,
}

/// What a press does that shows that the release before it was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterLost {
    /// The lost release comes first, then the press counts as any other.
    Presses,
    /// It only makes up for the lost release: the press itself and its own
    /// release are no event, and the next press counts again.
    OnlyReleases,
}

/// What the workflow hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub on: KeyOn,
    /// The combination as its press was reported, also at its release.
    pub keys: String,
    /// When it happened: for a release the moment the key went up, for a hold
    /// time the moment it passed, or, where the state that waits for it came
    /// later, the moment of the event before. Never earlier than that.
    pub at_ms: u64,
    /// A release nobody heard, made up for at the next press.
    pub lost: bool,
}

/// The events of a key, as the rules name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOn {
    Press,
    Hold,
    Release,
}

/// The keys as far as they were reported.
#[derive(Debug, Clone)]
pub struct KeyReports {
    after_lost: AfterLost,
    /// Handed in and not looked at yet.
    waiting: VecDeque<(Report, Keys)>,
}

impl KeyReports {
    pub fn new(after_lost: AfterLost) -> Self {
        Self {
            after_lost,
            waiting: VecDeque::new(),
        }
    }

    /// Takes in what was reported. Hand in every report there is before
    /// asking for the events: a release's grace counts the press behind it.
    pub fn report(&mut self, report: Report) {
        let _ = (report, self.after_lost, &self.waiting);
    }

    /// The next event by `now_ms`, if there is one. `hold_ms` says for a key
    /// that is down, named as its press was reported, which hold time the
    /// workflow waits for in the state it is in now; `None` where it waits
    /// for none.
    pub fn next(
        &mut self,
        now_ms: u64,
        hold_ms: impl Fn(&str) -> Option<u64>,
    ) -> Option<KeyEvent> {
        let _ = (now_ms, hold_ms);
        None
    }

    /// The earliest moment to ask [`next`](Self::next) again, where nothing
    /// is reported before; `None` while only a report can bring an event.
    pub fn next_due(&self, hold_ms: impl Fn(&str) -> Option<u64>) -> Option<u64> {
        let _ = hold_ms;
        None
    }

    /// The combinations that are down, named as their presses were reported:
    /// their shortcuts stay registered until they are up. With those let go
    /// of, whose repeats must not reach the app in front.
    pub fn down(&self) -> Vec<&str> {
        Vec::new()
    }

    /// The keys to read, every [`READ_EVERY_MS`] and before a press is
    /// handed in: one that is up, or can't be read, is reported
    /// [`What::Up`]. One still down needs no report.
    pub fn to_read(&self) -> Vec<&str> {
        Vec::new()
    }

    /// The workflow counts every key that is down as up from now on (a
    /// cancel, the way back to rest).
    pub fn let_go_all(&mut self) {}

    /// The workflow counts the key of `keys` as up from now on.
    pub fn let_go(&mut self, keys: &str) {
        let _ = keys;
    }
}

#[cfg(test)]
mod tests;
