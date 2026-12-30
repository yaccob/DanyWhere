//! DanyWhere: handy-keys' sluice of "Forward Typed Keys" as the debug
//! builds' door plays it (`super`), beside its keys in memory: there is no
//! event tap, so no key of the keyboard reaches it; the door "types" keys
//! into it (`type <n>`), counted only, never named (a key typed leaves no
//! trace of which key it was, `tapped_key_log`). Each change is noted, so
//! a run can read in which order the app closed and opened it and when it
//! pasted (the door's state.jsonl).
//!
//! What it keeps of the fork's `sluice.rs`, as far as DanyWhere uses it:
//! closing (a no-op while closed), opening with everything held let out, a
//! refresh that counts the hold time anew, and the sluice opening by itself
//! after its hold time without a word. The fork's mark, which let out the
//! keys typed before it, DanyWhere no longer uses: every typed key comes
//! after the dictation's work. A typed key is its press and its release, two
//! events, as the sluice counts them. What it leaves out: the replay's way
//! back through the tap (a key let out is out at once, so it never drains),
//! and the keys that act at once: a command, a window switch, a click and
//! a release key (every key typed here is an ordinary one).

use handy_keys::{Release, SluiceState};
use std::ops::{Bound, RangeBounds};
use std::time::{Duration, Instant};

/// Why held keys went out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Out {
    /// Everything, and the sluice opened (`open_all`).
    All,
    /// Everything, after the hold time without a word.
    HoldTime,
    /// What was typed within a time, to the application or nowhere (`release`).
    Within(Release),
}

impl Out {
    fn name(self) -> &'static str {
        match self {
            Out::All => "all",
            Out::HoldTime => "hold_time",
            Out::Within(Release::Replay) => "until",
            Out::Within(Release::Drop) => "nowhere",
        }
    }
}

/// One change of the sluice, as the door notes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Noted {
    Closed,
    /// Keys typed: held, or past an open sluice to the application.
    Typed {
        keys: usize,
        held: bool,
    },
    /// Keys let out.
    Out {
        keys: usize,
        why: Out,
    },
}

impl Noted {
    /// The note in one word and its numbers, as the run reads it.
    pub(crate) fn words(self) -> String {
        match self {
            Noted::Closed => "close".into(),
            Noted::Typed { keys, held: true } => format!("typed {keys} held"),
            Noted::Typed { keys, held: false } => format!("typed {keys} passed"),
            Noted::Out { keys, why } => format!("out {keys} {}", why.name()),
        }
    }
}

/// Events per typed key: its press and its release.
const EVENTS_PER_KEY: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    Open,
    Closed { since: Instant },
}

/// The sluice in memory.
#[derive(Debug)]
pub(crate) struct Sluice {
    gate: Gate,
    /// When each key held was typed, in order.
    held: Vec<Instant>,
    max_hold: Duration,
}

impl Sluice {
    pub(crate) fn new(max_hold: Duration) -> Self {
        Self {
            gate: Gate::Open,
            held: Vec::new(),
            max_hold,
        }
    }

    /// The hold time over without a word: everything goes out.
    fn expire(&mut self, now: Instant, noted: &mut Vec<Noted>) {
        if let Gate::Closed { since } = self.gate {
            if now >= since + self.max_hold {
                noted.extend(self.open(Out::HoldTime));
            }
        }
    }

    fn open(&mut self, why: Out) -> Option<Noted> {
        if self.gate == Gate::Open {
            return None;
        }
        let keys = std::mem::take(&mut self.held).len();
        self.gate = Gate::Open;
        Some(Noted::Out { keys, why })
    }

    pub(crate) fn close(&mut self, now: Instant) -> Vec<Noted> {
        let mut noted = Vec::new();
        self.expire(now, &mut noted);
        if self.gate == Gate::Open {
            self.gate = Gate::Closed { since: now };
            noted.push(Noted::Closed);
        }
        noted
    }

    /// `keys` ordinary keys typed now.
    pub(crate) fn type_keys(&mut self, keys: usize, now: Instant) -> Vec<Noted> {
        let mut noted = Vec::new();
        self.expire(now, &mut noted);
        let held = self.gate != Gate::Open;
        if held {
            self.held.extend(std::iter::repeat_n(now, keys));
        }
        noted.push(Noted::Typed { keys, held });
        noted
    }

    pub(crate) fn refresh(&mut self, now: Instant) -> Vec<Noted> {
        let mut noted = Vec::new();
        self.expire(now, &mut noted);
        if let Gate::Closed { since } = &mut self.gate {
            *since = now;
        }
        noted
    }

    /// Lets out, or throws away, what was typed within `typed`; it stays
    /// closed.
    pub(crate) fn release(
        &mut self,
        release: Release,
        typed: (Bound<Instant>, Bound<Instant>),
        now: Instant,
    ) -> Vec<Noted> {
        let mut noted = Vec::new();
        self.expire(now, &mut noted);
        if self.gate != Gate::Open {
            let held = self.held.len();
            self.held.retain(|at| !typed.contains(at));
            let (keys, why) = (held - self.held.len(), Out::Within(release));
            noted.push(Noted::Out { keys, why });
        }
        noted
    }

    /// Lets everything out and opens.
    pub(crate) fn open_all(&mut self, now: Instant) -> Vec<Noted> {
        let mut noted = Vec::new();
        self.expire(now, &mut noted);
        noted.extend(self.open(Out::All));
        noted
    }

    /// Its state now, and what the hold time did by now.
    pub(crate) fn state(&mut self, now: Instant) -> (SluiceState, Vec<Noted>) {
        let mut noted = Vec::new();
        self.expire(now, &mut noted);
        let held = self.held.len() * EVENTS_PER_KEY;
        let state = match self.gate {
            Gate::Open => SluiceState::Open,
            Gate::Closed { .. } => SluiceState::Closed { held },
        };
        (state, noted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: Duration = Duration::from_secs(10);

    impl Sluice {
        /// How many events its state says it holds.
        fn held(&mut self, now: Instant) -> (usize, Vec<Noted>) {
            let (state, noted) = self.state(now);
            let held = match state {
                SluiceState::Closed { held } => held,
                _ => 0,
            };
            (held, noted)
        }
    }

    fn words(noted: &[Noted]) -> Vec<String> {
        noted.iter().map(|n| n.words()).collect()
    }

    #[test]
    fn an_open_sluice_holds_nothing() {
        let t = Instant::now();
        let mut s = Sluice::new(HOLD);
        assert_eq!(words(&s.type_keys(1, t)), ["typed 1 passed"]);
        assert!(s.open_all(t).is_empty());
        assert_eq!(s.held(t).0, 0);
    }

    #[test]
    fn closing_twice_is_one_closing() {
        let t = Instant::now();
        let mut s = Sluice::new(HOLD);
        assert_eq!(words(&s.close(t)), ["close"]);
        s.type_keys(1, t);
        assert!(s.close(t).is_empty());
        s.type_keys(1, t);
        assert_eq!(s.held(t).0, 4, "two keys, four events, none let out");
    }

    #[test]
    fn keys_typed_while_closed_all_go_out_at_the_opening() {
        let t = Instant::now();
        let mut s = Sluice::new(HOLD);
        let mut seen = Vec::new();
        seen.extend(s.close(t));
        seen.extend(s.type_keys(2, t));
        seen.extend(s.refresh(t));
        seen.extend(s.type_keys(3, t));
        assert_eq!(s.held(t).0, 10, "five keys, ten events");
        seen.extend(s.open_all(t));
        assert_eq!(s.held(t).0, 0);
        assert_eq!(
            words(&seen),
            ["close", "typed 2 held", "typed 3 held", "out 5 all"]
        );
    }

    #[test]
    fn what_was_typed_within_a_time_goes_and_the_rest_waits() {
        let at = [0, 1, 2, 3].map(|s| Instant::now() + Duration::from_secs(s));
        let [_, begins, ends, after] = at;
        for (release, why) in [(Release::Drop, "nowhere"), (Release::Replay, "until")] {
            let recording = (Bound::Excluded(begins), Bound::Included(ends));
            let mut s = Sluice::new(HOLD);
            s.close(at[0]);
            for (keys, at) in (1..).zip(at) {
                s.type_keys(keys, at);
            }
            let went = s.release(release, recording, after);
            assert_eq!(words(&went), [format!("out 3 {why}")]);
            assert_eq!(words(&s.open_all(after)), ["out 7 all"]);
            assert!(s.release(release, recording, after).is_empty(), "open");
        }
    }

    #[test]
    fn an_empty_sluice_opened_says_so_with_no_keys() {
        let t = Instant::now();
        let mut s = Sluice::new(HOLD);
        s.close(t);
        assert_eq!(words(&s.open_all(t)), ["out 0 all"]);
    }

    #[test]
    fn it_opens_by_itself_after_its_hold_time_unless_refreshed() {
        let t = Instant::now();
        let mut s = Sluice::new(HOLD);
        s.close(t);
        s.type_keys(1, t);
        assert!(s.refresh(t + HOLD - Duration::from_secs(1)).is_empty());
        // Counted from the refresh: still closed after the first hold time.
        let (held, noted) = s.held(t + HOLD + Duration::from_secs(1));
        assert_eq!((held, noted.len()), (2, 0));
        let (held, noted) = s.held(t + HOLD * 2);
        assert_eq!(held, 0);
        assert_eq!(words(&noted), ["out 1 hold_time"]);
        assert_eq!(words(&s.type_keys(1, t + HOLD * 2)), ["typed 1 passed"]);
    }
}
