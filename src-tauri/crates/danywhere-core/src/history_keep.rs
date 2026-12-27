//! DanyWhere: how long History keeps its entries (the setting
//! `history_keep_for`), and the rules that decide what that limit deletes.
//!
//! Nobody may lose an entry through an update: the setting reads as
//! [`HistoryKeepFor::Forever`] wherever it is missing, also in a settings
//! file of any earlier version, and only a new installation gets
//! [`FOR_NEW_INSTALLATION`] ([`for_new_installation`]: no sign at all that
//! DanyWhere was here before). The old `history_limit` (5 out of the box)
//! never takes effect again.
//!
//! An entry's age is never judged by the computer's clock alone: a clock set
//! a year forward would make every entry look old. [`TrustedClock`] keeps an
//! estimate of today that runs no faster than the time since the system
//! started ([`Uptime`]), which nobody sets, and an entry goes only where both
//! that estimate and the computer's clock find it older than the limit
//! ([`TrustedClock::cutoff`]). Each entry is also noted at that estimate
//! shortly after it is made, so one made while the computer's clock was
//! set back isn't taken for old once the clock is right again
//! ([`aged_beyond`]).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

const DAY_SECONDS: i64 = 24 * 60 * 60;

/// How long History keeps an entry. An entry with ★ stays whatever this
/// says; the recordings have a limit of their own
/// (`RecordingStorageLimit`), independent of this one.
///
/// The names are spelled out, as `RecordingStorageLimit`'s are: serde's and
/// specta's `snake_case` disagree on digits.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
pub enum HistoryKeepFor {
    #[default]
    #[serde(rename = "forever")]
    Forever,
    #[serde(rename = "year_1")]
    Year1,
    #[serde(rename = "days_90")]
    Days90,
    #[serde(rename = "days_30")]
    Days30,
    #[serde(rename = "days_7")]
    Days7,
}

impl HistoryKeepFor {
    /// How many days an entry stays; `None` for ever.
    pub fn days(self) -> Option<i64> {
        match self {
            Self::Forever => None,
            Self::Year1 => Some(365),
            Self::Days90 => Some(90),
            Self::Days30 => Some(30),
            Self::Days7 => Some(7),
        }
    }

    /// How long an entry stays, in seconds; `None` for ever.
    pub fn seconds(self) -> Option<i64> {
        self.days().map(|days| days * DAY_SECONDS)
    }
}

/// What a new installation keeps (the user's decision on the design of
/// clearing History): 90 days.
pub const FOR_NEW_INSTALLATION: HistoryKeepFor = HistoryKeepFor::Days90;

/// What the start found of an earlier DanyWhere in the data folder, before
/// it wrote anything there itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallSigns {
    /// The settings file wasn't there at all (not empty, not unreadable,
    /// not gone from beside what an earlier run left).
    pub settings_file_new: bool,
    /// Whether `history.db` was there before this start opened it; `None`
    /// where that isn't known (History couldn't be opened).
    pub history_was_there: Option<bool>,
    /// Whatever else DanyWhere leaves in its data folder: a recording, a
    /// note beside one, a backup of the settings, a database set aside.
    pub other_traces: bool,
}

/// The limit to store at this start: [`FOR_NEW_INSTALLATION`] only where
/// nothing says that DanyWhere was here before; `None` leaves the setting
/// as it is, which an existing installation reads as for ever. When in
/// doubt, `None`.
pub fn for_new_installation(signs: InstallSigns) -> Option<HistoryKeepFor> {
    (signs.settings_file_new && signs.history_was_there == Some(false) && !signs.other_traces)
        .then_some(FOR_NEW_INSTALLATION)
}

/// The time since the system started, including the time it slept where the
/// system counts it; nobody sets it. `None` where it can't be read.
pub trait Uptime: Send + Sync {
    fn since_boot(&self) -> Option<Duration>;
}

/// No reading: History's own clock stands still, and the limit deletes only
/// what was old when it was first noted.
pub struct NoUptime;

impl Uptime for NoUptime {
    fn since_boot(&self) -> Option<Duration> {
        None
    }
}

/// History's own estimate of today, kept in its database between starts
/// (`history_clock`): `trusted` in Unix seconds, and the [`Uptime`] read
/// when it was last brought forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustedClock {
    pub trusted: i64,
    pub uptime: Option<i64>,
}

impl TrustedClock {
    /// The clock brought forward to now: by the time the system has run
    /// since the last reading, never by more. Where the system started
    /// again in between, only the time since that start counts, which is
    /// less than what passed. The computer's clock moves it neither way: one
    /// set forward moves it no faster, and one set back doesn't hold it
    /// back, so an entry made meanwhile is noted at about its real time
    /// ([`aged_beyond`]); it never runs ahead of the real time, and what it
    /// deletes is judged against the computer's clock too
    /// ([`Self::cutoff`]). Without a note yet it starts at the newest
    /// entry, or now without one, whichever is earlier.
    pub fn advance(
        before: Option<Self>,
        now: i64,
        uptime: Option<Duration>,
        newest_entry: Option<i64>,
    ) -> Self {
        let uptime = uptime.map(|u| i64::try_from(u.as_secs()).unwrap_or(i64::MAX));
        let Some(before) = before else {
            return Self {
                trusted: newest_entry.map_or(now, |newest| newest.min(now)),
                uptime,
            };
        };
        let ran = match (before.uptime, uptime) {
            // The same start of the system, or a later one that has already
            // run longer: at most what passed.
            (Some(then), Some(now_up)) if now_up >= then => now_up - then,
            // It started again: what passed is at least the time since.
            (Some(_), Some(now_up)) => now_up,
            // Nothing to measure by: no time counts.
            _ => 0,
        };
        Self {
            trusted: before.trusted.saturating_add(ran),
            uptime,
        }
    }

    /// The entries made before this moment (Unix seconds) are older than
    /// `keep`, by this clock and by the computer's clock alike; `None` keeps
    /// every entry.
    pub fn cutoff(self, now: i64, keep: HistoryKeepFor) -> Option<i64> {
        let seconds = keep.seconds()?;
        Some(self.trusted.min(now).saturating_sub(seconds))
    }
}

/// Whether the limit by age takes an entry made at `made` by the
/// computer's clock and noted at `noted` by History's own clock, for a
/// `cutoff` of [`TrustedClock::cutoff`]: only where both are before it. An
/// entry made while the computer's clock was behind has an early `made`
/// and a `noted` of about its real time, so it stays until it is old by
/// that; an entry from before History noted its clock has no `noted` and
/// is judged by `made` alone, as it was before.
pub fn aged_beyond(made: i64, noted: Option<i64>, cutoff: i64) -> bool {
    made < cutoff && noted.is_none_or(|noted| noted < cutoff)
}

#[cfg(test)]
mod tests;
