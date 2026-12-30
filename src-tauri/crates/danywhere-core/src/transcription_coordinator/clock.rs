//! The clock of a run: milliseconds, as the workflow counts them, from the
//! moments events are told with. Used by the coordinator's own run
//! ([`super::follow`]) and by the one by the rules ([`super::by_rules`]).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// What the first moment told is: later ones count up from it, and one told
/// late, which came before, counts down. No moment before the first is ever
/// asked of the system: on Windows there is none before the computer's start,
/// so a run that began soon after that counted all of them as the same.
const FIRST_MS: u64 = 3_600_000;
/// How many moments are kept to the nanosecond: more than are told while a key
/// waits for its release.
const KEPT: usize = 64;

#[derive(Debug, Clone, Default)]
pub(super) struct RunClock {
    first: Option<Instant>,
    /// The last moments told, the first one of each millisecond.
    told: VecDeque<(u64, Instant)>,
}

impl RunClock {
    /// `at` in milliseconds; the first one told begins the clock.
    pub(super) fn ms(&mut self, at: Instant) -> u64 {
        let first = *self.first.get_or_insert(at);
        let ms = match at.checked_duration_since(first) {
            Some(after) => FIRST_MS + after.as_millis() as u64,
            None => {
                let before = first.duration_since(at).as_micros().div_ceil(1_000);
                FIRST_MS.saturating_sub(before as u64)
            }
        };
        if self.told(ms).is_none() {
            self.told.push_back((ms, at));
            if self.told.len() > KEPT {
                self.told.pop_front();
            }
        }
        ms
    }

    fn told(&self, ms: u64) -> Option<Instant> {
        let told = self.told.iter().rev().find(|(told, _)| *told == ms);
        told.map(|(_, at)| *at)
    }

    /// The moment of `ms`, the very one that was told where one was; none
    /// before anything was told.
    pub(super) fn at(&self, ms: u64) -> Option<Instant> {
        let first = self.first?;
        if let Some(told) = self.told(ms) {
            return Some(told);
        }
        Some(match ms.checked_sub(FIRST_MS) {
            Some(after) => first + Duration::from_millis(after),
            // One before the system knows any is its first.
            None => first
                .checked_sub(Duration::from_millis(FIRST_MS - ms))
                .unwrap_or(first),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The earliest moment this system can name.
    fn earliest() -> Instant {
        let now = Instant::now();
        let (mut can, mut cannot) = (Duration::ZERO, Duration::MAX);
        while cannot - can > Duration::from_nanos(1) {
            let middle = can + (cannot - can) / 2;
            match now.checked_sub(middle) {
                Some(_) => can = middle,
                None => cannot = middle,
            }
        }
        now - can
    }

    /// The keyboard library knows when a key was pressed to the nanosecond: one
    /// typed within the same millisecond stays on its side of the exit.
    #[test]
    fn a_moment_told_comes_back_to_the_nanosecond() {
        let mut clock = RunClock::default();
        let told = Instant::now();
        clock.ms(told);
        for after in [250, 1_200_700, 90_000_001] {
            let at = told + Duration::from_nanos(after);
            let ms = clock.ms(at);
            let first = if after < 1_000_000 { told } else { at };
            assert_eq!(clock.at(ms), Some(first), "{after} ns after");
        }
    }

    /// Half a second after the earliest moment there is, as soon after the
    /// computer's start: what is told late still comes before.
    #[test]
    fn a_moment_before_the_first_one_counts_as_before_it_however_early_that_is() {
        let first = earliest() + Duration::from_millis(500);
        assert_eq!(first.checked_sub(Duration::from_secs(1)), None);
        let mut clock = RunClock::default();
        assert_eq!(clock.at(0), None);
        let ms = clock.ms(first);
        assert_eq!(clock.ms(first - Duration::from_millis(300)), ms - 300);
        assert_eq!(clock.ms(first + Duration::from_millis(40)), ms + 40);
        for apart in [-300_i64, 0, 40] {
            let told = ms.checked_add_signed(apart).unwrap();
            let at = clock.at(told).unwrap();
            assert_eq!(clock.ms(at), told, "{apart}");
        }
    }
}
