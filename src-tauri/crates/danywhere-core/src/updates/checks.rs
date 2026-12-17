//! DanyWhere: when a running DanyWhere looks for an update. The setting
//! `update_checks` says how often: at the start and once a day (`daily`,
//! a new installation's), only at the start (`start`), or never (`never`).
//! It replaced the switch `update_checks_enabled` (on: `daily`, off:
//! `never`, `settings::migrations`).
//!
//! The rule takes what came of the looks of this run and the time: the
//! last look counts, whatever the clock said of the ones before; one that
//! got an answer (an update or none) counts a day, one that failed is
//! tried again after an hour. A clock set back before the last look counts
//! as due, so a wrong clock can't hold looks off for long. Whether this
//! copy may install what it finds is another question (`super::way`).

use serde::{Deserialize, Serialize};
use specta::Type;

/// How often DanyWhere looks for an update.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChecks {
    /// At the start and once a day while it runs.
    #[default]
    Daily,
    /// Only at the start.
    Start,
    /// Never by itself; "Check for Updates…" still looks when asked.
    Never,
}

impl UpdateChecks {
    /// The setting a stored switch `update_checks_enabled` meant.
    pub fn of_switch(enabled: bool) -> Self {
        if enabled {
            Self::Daily
        } else {
            Self::Never
        }
    }

    /// Whether DanyWhere looks by itself at all.
    pub fn looks(self) -> bool {
        self != Self::Never
    }
}

/// A look that got an answer counts this long.
pub const LOOK_EVERY_MS: u64 = 24 * 60 * 60 * 1000;

/// After a failed look (no network, say), the next try waits this long.
pub const RETRY_AFTER_FAILURE_MS: u64 = 60 * 60 * 1000;

/// What came of a look for an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookOutcome {
    /// An answer came: an update, or none.
    Answered,
    /// No answer (no network, say).
    Failed,
}

/// One look, at a moment of the wall clock in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub at: u64,
    pub outcome: LookOutcome,
}

/// What came of this run's looks: the last one with its outcome, whatever
/// the clock said of the ones before (a failure while the clock ran ahead
/// is over once a later look got its answer), and whether any got an
/// answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LookHistory {
    /// The last look of this run, `None` before the first.
    pub last: Option<Look>,
    /// Whether a look of this run got an answer.
    pub answered_once: bool,
}

impl LookHistory {
    /// This history with `look` as the last one.
    pub fn after(self, look: Look) -> Self {
        Self {
            last: Some(look),
            answered_once: self.answered_once || look.outcome == LookOutcome::Answered,
        }
    }
}

/// Whether a look for an update is due at `now` with the setting `checks`
/// and this run's looks so far (none: the look at the start).
pub fn look_due(checks: UpdateChecks, history: LookHistory, now: u64) -> bool {
    let waited = |since: u64, wait: u64| now < since || now - since >= wait;
    let Some(last) = history.last else {
        return checks.looks();
    };
    let wait = match last.outcome {
        LookOutcome::Answered => LOOK_EVERY_MS,
        LookOutcome::Failed => RETRY_AFTER_FAILURE_MS,
    };
    match checks {
        UpdateChecks::Never => false,
        // The look at the start got its answer: no more in this run.
        UpdateChecks::Start if history.answered_once => false,
        UpdateChecks::Start | UpdateChecks::Daily => waited(last.at, wait),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = LOOK_EVERY_MS;
    const HOUR: u64 = RETRY_AFTER_FAILURE_MS;
    /// 2026-12-17 09:00 UTC.
    const T: u64 = 1_797_498_000_000;

    fn answered(at: u64) -> LookHistory {
        LookHistory::default().after(Look {
            at,
            outcome: LookOutcome::Answered,
        })
    }

    fn failed(at: u64) -> LookHistory {
        LookHistory::default().after(Look {
            at,
            outcome: LookOutcome::Failed,
        })
    }

    fn then_answered(history: LookHistory, at: u64) -> LookHistory {
        history.after(Look {
            at,
            outcome: LookOutcome::Answered,
        })
    }

    fn then_failed(history: LookHistory, at: u64) -> LookHistory {
        history.after(Look {
            at,
            outcome: LookOutcome::Failed,
        })
    }

    #[test]
    fn every_setting_but_never_looks_at_the_start() {
        assert!(look_due(UpdateChecks::Daily, LookHistory::default(), T));
        assert!(look_due(UpdateChecks::Start, LookHistory::default(), T));
        assert!(!look_due(UpdateChecks::Never, LookHistory::default(), T));
    }

    #[test]
    fn daily_looks_again_after_a_day() {
        assert!(!look_due(UpdateChecks::Daily, answered(T), T + DAY - 1));
        assert!(look_due(UpdateChecks::Daily, answered(T), T + DAY));
        // Running for days: each day once.
        assert!(look_due(
            UpdateChecks::Daily,
            answered(T + 3 * DAY),
            T + 4 * DAY
        ));
    }

    #[test]
    fn start_looks_only_once_it_got_an_answer() {
        assert!(!look_due(UpdateChecks::Start, answered(T), T + DAY));
        assert!(!look_due(UpdateChecks::Start, answered(T), T + 30 * DAY));
    }

    #[test]
    fn a_failed_look_is_tried_again_after_an_hour() {
        for checks in [UpdateChecks::Daily, UpdateChecks::Start] {
            assert!(!look_due(checks, failed(T), T + HOUR - 1), "{checks:?}");
            assert!(look_due(checks, failed(T), T + HOUR), "{checks:?}");
        }
        // A failure after an answer: an hour, not a day.
        let history = then_failed(answered(T), T + DAY);
        assert!(!look_due(UpdateChecks::Daily, history, T + DAY + HOUR - 1));
        assert!(look_due(UpdateChecks::Daily, history, T + DAY + HOUR));
        // An answer after a failure: a day.
        let history = then_answered(failed(T), T + HOUR);
        assert!(!look_due(UpdateChecks::Daily, history, T + 2 * HOUR));
        assert!(!look_due(UpdateChecks::Start, history, T + 2 * DAY));
    }

    #[test]
    fn a_failure_while_the_clock_ran_ahead_holds_no_look_due() {
        // The clock ran a year ahead, a look failed then; the clock was
        // set right and the next look got its answer.
        let history = then_answered(failed(T + 365 * DAY), T);
        assert!(!look_due(UpdateChecks::Daily, history, T + HOUR));
        assert!(!look_due(UpdateChecks::Daily, history, T + DAY - 1));
        assert!(look_due(UpdateChecks::Daily, history, T + DAY));
    }

    #[test]
    fn never_never_looks() {
        assert!(!look_due(UpdateChecks::Never, answered(T), T + 100 * DAY));
        assert!(!look_due(UpdateChecks::Never, failed(T), T + 100 * DAY));
    }

    #[test]
    fn a_clock_set_back_counts_as_due() {
        assert!(look_due(UpdateChecks::Daily, answered(T), T - 1));
        assert!(look_due(UpdateChecks::Daily, failed(T), T - 1));
        assert!(look_due(UpdateChecks::Start, failed(T), T - 1));
        // An answer at the start stays the answer of this run, also where
        // a look asked by hand failed after it.
        assert!(!look_due(UpdateChecks::Start, answered(T), T - DAY));
        let history = then_failed(answered(T), T + HOUR);
        assert!(!look_due(UpdateChecks::Start, history, T + 3 * HOUR));
    }

    #[test]
    fn the_switch_of_before_means_daily_or_never() {
        assert_eq!(UpdateChecks::of_switch(true), UpdateChecks::Daily);
        assert_eq!(UpdateChecks::of_switch(false), UpdateChecks::Never);
        assert_eq!(UpdateChecks::default(), UpdateChecks::Daily);
    }

    #[test]
    fn the_setting_is_stored_by_its_names() {
        for (checks, name) in [
            (UpdateChecks::Daily, "daily"),
            (UpdateChecks::Start, "start"),
            (UpdateChecks::Never, "never"),
        ] {
            assert_eq!(serde_json::to_value(checks).unwrap(), name);
        }
    }
}
