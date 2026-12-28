//! The clock of a run: milliseconds, as the workflow counts them, from the
//! moments events are told with. Used by the coordinator's own run
//! ([`super::follow`]) and by the one by the rules ([`super::by_rules`]).

use std::time::{Duration, Instant};

/// What the first moment told is: later ones count up from it, and one told
/// late, which came before, counts down. No moment before the first is ever
/// asked of the system: on Windows there is none before the computer's start,
/// so a run that began soon after that counted all of them as the same.
const FIRST_MS: u64 = 3_600_000;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct RunClock {
    first: Option<Instant>,
}

impl RunClock {
    /// `at` in milliseconds; the first one told begins the clock.
    pub(super) fn ms(&mut self, at: Instant) -> u64 {
        let first = *self.first.get_or_insert(at);
        match at.checked_duration_since(first) {
            Some(after) => FIRST_MS + after.as_millis() as u64,
            None => {
                let before = first.duration_since(at).as_micros().div_ceil(1_000);
                FIRST_MS.saturating_sub(before as u64)
            }
        }
    }

    /// The moment of `ms`; none before anything was told.
    pub(super) fn at(&self, ms: u64) -> Option<Instant> {
        let first = self.first?;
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
