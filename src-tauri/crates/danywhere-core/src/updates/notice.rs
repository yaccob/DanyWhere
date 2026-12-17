//! DanyWhere: when a version found is announced by itself, and how the
//! person puts it off. What it knows is kept in the settings
//! (`update_notice`), so that a start doesn't announce a version again.
//!
//! - A version is announced once by itself: never while a dictation is
//!   recorded, transcribed, post-processed or inserted (any phase but
//!   `DictationPhase::Idle`), and only once a minute went by without a new
//!   one (`QUIET_MS`). A run without a window, or one that runs for days,
//!   follows the same rule: it takes no window and no start.
//! - "Later" (or the cross): not announced again by itself; the tray's dot,
//!   the menu's line and the window's word stay ([`UpdateOffer::shows`]).
//! - "Remind me in a week": announced a second time seven days later
//!   (`REMIND_AFTER_MS`), then no more.
//! - "Skip this version": the dot, the line and the word go too, until a
//!   newer version comes; it can be taken back.
//! - What was announced and chosen holds for exactly the version it is
//!   about: a newer version always begins anew, and so does an older one
//!   found after the newer one was withdrawn, which is announced once as
//!   any version and is neither skipped nor put off by the newer one's
//!   choice.
//! - The offer says whether the reminder came ([`UpdateOffer::reminded`]),
//!   so the window leaves "Remind me in a week" out then.
//!
//! A clock set back before a "remind me" counts the week as over, as the
//! looks count a clock set back as due (`super::checks`): a wrong clock
//! can't hold the reminder off for long.

use super::version::{compare, newer};
use crate::transcription_coordinator::DictationPhase;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::cmp::Ordering;

/// How long no dictation may have begun before a notice comes.
pub const QUIET_MS: u64 = 60 * 1000;

/// How long "Remind me in a week" waits.
pub const REMIND_AFTER_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// What the person chose for the version announced.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdatePutOff {
    /// Nothing yet.
    #[default]
    Open,
    /// "Later" or the cross.
    Later,
    /// "Remind me in a week", chosen at this moment.
    Remind {
        /// When it was chosen, in milliseconds of the wall clock.
        chosen_at: u64,
    },
    /// "Skip this version".
    Skipped,
}

/// What is known of the newest version found, kept in the settings.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type, Default)]
#[serde(default)]
pub struct UpdateNotice {
    /// The newest version found that this is about; empty: none yet.
    pub version: String,
    /// It was announced by itself.
    pub told: bool,
    /// It was announced a second time after "Remind me in a week".
    pub reminded: bool,
    /// What the person chose.
    pub put_off: UpdatePutOff,
}

/// What a choice of the person was.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChoice {
    /// "Later" or the cross.
    Later,
    /// "Remind me in a week".
    RemindInAWeek,
    /// "Skip this version".
    Skip,
}

/// Where the dictations are at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// The phase of the dictation the coordinator publishes.
    pub phase: DictationPhase,
    /// When the phase last went back to idle, in milliseconds of the wall
    /// clock; `None` where no dictation ran in this run.
    pub idle_since: Option<u64>,
    /// Now, in milliseconds of the wall clock.
    pub now: u64,
}

impl Moment {
    /// No dictation is under way and none began for a minute. A clock set
    /// back before the last dictation's end counts as a minute gone: that
    /// dictation is over, and nothing else could wait for it.
    pub fn quiet(&self) -> bool {
        self.phase == DictationPhase::Idle
            && self
                .idle_since
                .is_none_or(|idle| self.now < idle || self.now - idle >= QUIET_MS)
    }
}

/// A version found as the person meets it.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct UpdateOffer {
    /// The version found.
    pub version: String,
    /// The tray's dot, the menu's line and the window's word show it.
    pub shows: bool,
    /// It is skipped: shown only where skipping can be taken back.
    pub skipped: bool,
    /// Announce it now, by itself.
    pub announce_now: bool,
    /// It was announced a second time after "Remind me in a week": the
    /// window offers no reminder any more.
    pub reminded: bool,
}

impl UpdateNotice {
    /// The state once `found` was found: what was announced and chosen
    /// holds for exactly the version it is about, so any other version,
    /// newer or older (the newer one was withdrawn), begins anew; one that
    /// names no version changes nothing.
    pub fn with_found(&self, found: &str) -> Self {
        let begins_anew = super::version::Version::parse(found).is_some() && !self.is_about(found);
        if begins_anew {
            Self {
                version: found.trim().to_string(),
                ..Self::default()
            }
        } else {
            self.clone()
        }
    }

    /// The state once `found` was announced by itself.
    pub fn announced(&self, found: &str) -> Self {
        let mut next = self.with_found(found);
        if !next.is_about(found) {
            return next;
        }
        if matches!(next.put_off, UpdatePutOff::Remind { .. }) {
            next.reminded = true;
            next.put_off = UpdatePutOff::Later;
        }
        next.told = true;
        next
    }

    /// The state once the person chose `choice` for `found` at `now`.
    pub fn chose(&self, found: &str, choice: UpdateChoice, now: u64) -> Self {
        let mut next = self.with_found(found);
        if !next.is_about(found) {
            return next;
        }
        next.told = true;
        next.put_off = match choice {
            UpdateChoice::Later => UpdatePutOff::Later,
            // A second reminder was the last one.
            UpdateChoice::RemindInAWeek if next.reminded => UpdatePutOff::Later,
            UpdateChoice::RemindInAWeek => UpdatePutOff::Remind { chosen_at: now },
            UpdateChoice::Skip => UpdatePutOff::Skipped,
        };
        next
    }

    /// The state once the person took the skip of the version back: it
    /// shows again and isn't announced again by itself.
    pub fn skip_taken_back(&self) -> Self {
        let mut next = self.clone();
        if next.put_off == UpdatePutOff::Skipped {
            next.put_off = UpdatePutOff::Later;
            next.told = true;
        }
        next
    }

    /// Whether this state is about `found` itself.
    fn is_about(&self, found: &str) -> bool {
        compare(found, &self.version) == Some(Ordering::Equal)
    }
}

/// What `found` is to the person at `moment`, with `installed` running and
/// `notice` kept: `None` where it is no update.
pub fn offer(
    notice: &UpdateNotice,
    installed: &str,
    found: &str,
    moment: Moment,
) -> Option<UpdateOffer> {
    if !newer(found, installed) {
        return None;
    }
    let state = notice.with_found(found);
    let skipped = state.put_off == UpdatePutOff::Skipped;
    let due = match state.put_off {
        UpdatePutOff::Open => !state.told,
        UpdatePutOff::Remind { chosen_at } => {
            !state.reminded && (moment.now < chosen_at || moment.now - chosen_at >= REMIND_AFTER_MS)
        }
        UpdatePutOff::Later | UpdatePutOff::Skipped => false,
    };
    Some(UpdateOffer {
        version: found.trim().to_string(),
        shows: !skipped,
        skipped,
        announce_now: due && moment.quiet(),
        reminded: state.reminded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcription_coordinator::FlowStep;

    /// 2026-12-17 09:00 UTC.
    const T: u64 = 1_797_498_000_000;
    const MINUTE: u64 = 60 * 1000;
    const DAY: u64 = 24 * 60 * MINUTE;

    fn idle_at(now: u64) -> Moment {
        Moment {
            phase: DictationPhase::Idle,
            idle_since: None,
            now,
        }
    }

    fn after_dictation(ended: u64, now: u64) -> Moment {
        Moment {
            phase: DictationPhase::Idle,
            idle_since: Some(ended),
            now,
        }
    }

    fn announces(notice: &UpdateNotice, found: &str, moment: Moment) -> bool {
        offer(notice, "0.11.0", found, moment).is_some_and(|o| o.announce_now)
    }

    fn shows(notice: &UpdateNotice, found: &str) -> bool {
        offer(notice, "0.11.0", found, idle_at(T)).is_some_and(|o| o.shows)
    }

    #[test]
    fn a_version_found_is_announced_once() {
        let notice = UpdateNotice::default();
        assert!(announces(&notice, "0.12.0", idle_at(T)));
        let told = notice.announced("0.12.0");
        assert!(!announces(&told, "0.12.0", idle_at(T + MINUTE)));
        assert!(!announces(&told, "0.12.0", idle_at(T + 30 * DAY)));
        // It still shows: dot, line and word.
        assert!(shows(&told, "0.12.0"));
    }

    #[test]
    fn no_update_offers_nothing() {
        let notice = UpdateNotice::default();
        assert_eq!(offer(&notice, "0.11.0", "0.11.0", idle_at(T)), None);
        assert_eq!(offer(&notice, "0.11.0", "0.10.9", idle_at(T)), None);
        assert_eq!(offer(&notice, "0.11.0", "", idle_at(T)), None);
        assert_eq!(offer(&notice, "0.9.10", "0.9.9", idle_at(T)), None);
    }

    #[test]
    fn versions_compare_as_numbers() {
        let notice = UpdateNotice::default();
        let found = offer(&notice, "0.9.9", "0.9.10", idle_at(T)).unwrap();
        assert!(found.announce_now);
        assert_eq!(found.version, "0.9.10");
        // 0.9.10 after 0.9.9 begins anew.
        let told = notice.announced("0.9.9");
        assert!(
            offer(&told, "0.9.8", "0.9.10", idle_at(T))
                .unwrap()
                .announce_now
        );
        assert!(
            !offer(&told, "0.9.8", "0.9.9", idle_at(T))
                .unwrap()
                .announce_now
        );
        // The same version, written another way, is the one announced.
        assert!(
            !offer(&told, "0.9.8", "v0.9.9", idle_at(T))
                .unwrap()
                .announce_now
        );
    }

    #[test]
    fn never_while_a_dictation_is_at_work() {
        let notice = UpdateNotice::default();
        for phase in [
            DictationPhase::Starting,
            DictationPhase::Recording {
                locked: false,
                shown: true,
            },
            DictationPhase::Recording {
                locked: true,
                shown: true,
            },
            DictationPhase::Recording {
                locked: false,
                shown: false,
            },
            DictationPhase::Processing {
                step: FlowStep::Transcribing,
                cancelled: false,
            },
            DictationPhase::Processing {
                step: FlowStep::PostProcessing,
                cancelled: false,
            },
            DictationPhase::Processing {
                step: FlowStep::Transcribing,
                cancelled: true,
            },
            DictationPhase::Inserting,
        ] {
            let moment = Moment {
                phase,
                idle_since: None,
                now: T,
            };
            assert!(!announces(&notice, "0.12.0", moment), "{phase:?}");
            // It shows all the same, where the person looks.
            assert!(offer(&notice, "0.11.0", "0.12.0", moment).unwrap().shows);
        }
    }

    #[test]
    fn only_after_a_minute_without_a_new_dictation() {
        let notice = UpdateNotice::default();
        assert!(!announces(&notice, "0.12.0", after_dictation(T, T)));
        assert!(!announces(
            &notice,
            "0.12.0",
            after_dictation(T, T + MINUTE - 1)
        ));
        assert!(announces(&notice, "0.12.0", after_dictation(T, T + MINUTE)));
    }

    #[test]
    fn running_for_days_follows_the_same_rule() {
        // Found on the fourth day, between two dictations.
        let notice = UpdateNotice::default();
        let day4 = T + 4 * DAY;
        assert!(!announces(
            &notice,
            "0.12.0",
            after_dictation(day4, day4 + 10_000)
        ));
        assert!(announces(
            &notice,
            "0.12.0",
            after_dictation(day4, day4 + MINUTE)
        ));
        // Started without a window: no dictation yet, at once.
        assert!(announces(&notice, "0.12.0", idle_at(T)));
    }

    #[test]
    fn a_clock_set_back_after_a_dictation_counts_as_quiet() {
        let notice = UpdateNotice::default();
        assert!(announces(&notice, "0.12.0", after_dictation(T, T - DAY)));
    }

    #[test]
    fn later_keeps_it_showing_without_announcing_it() {
        let later =
            UpdateNotice::default()
                .announced("0.12.0")
                .chose("0.12.0", UpdateChoice::Later, T);
        assert!(!announces(&later, "0.12.0", idle_at(T + 30 * DAY)));
        assert!(shows(&later, "0.12.0"));
        // Chosen without an announcement first (from the menu): the same.
        let later = UpdateNotice::default().chose("0.12.0", UpdateChoice::Later, T);
        assert!(!announces(&later, "0.12.0", idle_at(T + 30 * DAY)));
        assert!(shows(&later, "0.12.0"));
    }

    #[test]
    fn remind_me_announces_once_more_after_seven_days_then_never() {
        let remind = UpdateNotice::default().announced("0.12.0").chose(
            "0.12.0",
            UpdateChoice::RemindInAWeek,
            T,
        );
        assert!(!announces(&remind, "0.12.0", idle_at(T + 7 * DAY - 1)));
        assert!(shows(&remind, "0.12.0"));
        assert!(announces(&remind, "0.12.0", idle_at(T + 7 * DAY)));
        // Not in a dictation.
        assert!(!announces(
            &remind,
            "0.12.0",
            after_dictation(T + 7 * DAY, T + 7 * DAY + 1)
        ));
        let reminded = remind.announced("0.12.0");
        assert!(!announces(&reminded, "0.12.0", idle_at(T + 14 * DAY)));
        assert!(shows(&reminded, "0.12.0"));
        // Choosing it again gives no third time.
        let again = reminded.chose("0.12.0", UpdateChoice::RemindInAWeek, T + 8 * DAY);
        assert!(!announces(&again, "0.12.0", idle_at(T + 30 * DAY)));
        assert!(shows(&again, "0.12.0"));
    }

    #[test]
    fn a_clock_set_back_before_remind_me_counts_the_week_as_over() {
        let remind = UpdateNotice::default().chose("0.12.0", UpdateChoice::RemindInAWeek, T);
        assert!(announces(&remind, "0.12.0", idle_at(T - 1)));
        assert!(!announces(&remind, "0.12.0", idle_at(T + DAY)));
    }

    #[test]
    fn skip_hides_it_until_a_newer_version_and_can_be_taken_back() {
        let skipped =
            UpdateNotice::default()
                .announced("0.12.0")
                .chose("0.12.0", UpdateChoice::Skip, T);
        let found = offer(&skipped, "0.11.0", "0.12.0", idle_at(T + 30 * DAY)).unwrap();
        assert!(!found.shows);
        assert!(found.skipped);
        assert!(!found.announce_now);
        // Taken back: it shows, and isn't announced again by itself.
        let back = skipped.skip_taken_back();
        let found = offer(&back, "0.11.0", "0.12.0", idle_at(T + 30 * DAY)).unwrap();
        assert!(found.shows);
        assert!(!found.skipped);
        assert!(!found.announce_now);
        // A newer version comes: anew.
        assert!(announces(&skipped, "0.12.1", idle_at(T + 31 * DAY)));
        assert!(shows(&skipped, "0.12.1"));
    }

    #[test]
    fn a_newer_version_always_begins_anew() {
        for choice in [
            UpdateChoice::Later,
            UpdateChoice::RemindInAWeek,
            UpdateChoice::Skip,
        ] {
            let before = UpdateNotice::default()
                .announced("0.12.0")
                .chose("0.12.0", choice, T);
            assert!(
                announces(&before, "0.13.0", idle_at(T + MINUTE)),
                "{choice:?}"
            );
            let anew = before.with_found("0.13.0");
            assert_eq!(anew.version, "0.13.0");
            assert!(!anew.told);
            assert_eq!(anew.put_off, UpdatePutOff::Open);
        }
        let reminded = UpdateNotice::default()
            .chose("0.12.0", UpdateChoice::RemindInAWeek, T)
            .announced("0.12.0");
        assert!(!reminded.with_found("0.12.1").reminded);
    }

    #[test]
    fn what_was_chosen_holds_for_exactly_that_version() {
        // 0.12.0 was announced and skipped, then withdrawn: the newest is
        // 0.11.5 now, which nobody was told of nor skipped.
        let skipped =
            UpdateNotice::default()
                .announced("0.12.0")
                .chose("0.12.0", UpdateChoice::Skip, T);
        let found = offer(&skipped, "0.11.0", "0.11.5", idle_at(T + DAY)).unwrap();
        assert!(found.shows);
        assert!(!found.skipped);
        assert!(found.announce_now);
        // Skipping 0.11.5 skips it.
        let both = skipped.chose("0.11.5", UpdateChoice::Skip, T + DAY);
        let found = offer(&both, "0.11.0", "0.11.5", idle_at(T + 2 * DAY)).unwrap();
        assert!(!found.shows);
        assert!(found.skipped);
        // Later and a reminder for 0.11.5 hold too.
        let later = skipped.chose("0.11.5", UpdateChoice::Later, T + DAY);
        assert!(!announces(&later, "0.11.5", idle_at(T + 30 * DAY)));
        assert!(shows(&later, "0.11.5"));
        let remind = skipped.chose("0.11.5", UpdateChoice::RemindInAWeek, T + DAY);
        assert!(!announces(&remind, "0.11.5", idle_at(T + 2 * DAY)));
        assert!(announces(&remind, "0.11.5", idle_at(T + 8 * DAY)));
    }

    #[test]
    fn a_withdrawn_version_announced_leaves_the_older_one_to_its_own() {
        // 0.12.0 was announced, then withdrawn: 0.11.5 is the newest, and
        // is announced once as any version.
        let told = UpdateNotice::default().announced("0.12.0");
        assert!(announces(&told, "0.11.5", idle_at(T + MINUTE)));
        let told_older = told.announced("0.11.5");
        assert_eq!(told_older.version, "0.11.5");
        assert!(!announces(&told_older, "0.11.5", idle_at(T + DAY)));
        assert!(shows(&told_older, "0.11.5"));
        // Withdrawn down to the installed version: no update.
        assert_eq!(offer(&told, "0.11.0", "0.11.0", idle_at(T)), None);
    }

    #[test]
    fn the_offer_says_whether_the_reminder_came() {
        let reminder = |notice: &UpdateNotice, now| {
            offer(notice, "0.11.0", "0.12.0", idle_at(now))
                .unwrap()
                .reminded
        };
        let notice = UpdateNotice::default();
        assert!(!reminder(&notice, T));
        let remind = notice
            .announced("0.12.0")
            .chose("0.12.0", UpdateChoice::RemindInAWeek, T);
        assert!(!reminder(&remind, T + DAY));
        let reminded = remind.announced("0.12.0");
        assert!(reminder(&reminded, T + 8 * DAY));
        // A newer version begins anew, with its reminder.
        assert!(
            !offer(&reminded, "0.11.0", "0.12.1", idle_at(T + 9 * DAY))
                .unwrap()
                .reminded
        );
    }

    #[test]
    fn a_state_from_an_update_installed_since_begins_anew() {
        // 0.12.0 was skipped, then installed by hand; 0.12.1 comes.
        let skipped = UpdateNotice::default().chose("0.12.0", UpdateChoice::Skip, T);
        let found = offer(&skipped, "0.12.0", "0.12.1", idle_at(T + DAY)).unwrap();
        assert!(found.announce_now);
        assert!(found.shows);
    }

    #[test]
    fn what_names_no_version_changes_nothing() {
        let told = UpdateNotice::default().announced("0.12.0");
        assert_eq!(told.with_found("garbage"), told);
        // A stored version that can't be read gives way.
        let broken = UpdateNotice {
            version: "x".to_string(),
            told: true,
            ..UpdateNotice::default()
        };
        assert!(announces(&broken, "0.12.0", idle_at(T)));
    }

    #[test]
    fn the_state_is_stored_and_read_again() {
        let notice = UpdateNotice::default().chose("0.12.0", UpdateChoice::RemindInAWeek, T);
        let stored = serde_json::to_value(&notice).unwrap();
        assert_eq!(
            stored,
            serde_json::json!({
                "version": "0.12.0",
                "told": true,
                "reminded": false,
                "put_off": { "kind": "remind", "chosen_at": T },
            })
        );
        let back: UpdateNotice = serde_json::from_value(stored).unwrap();
        assert_eq!(back, notice);
        // A part missing reads as its default.
        let partial: UpdateNotice =
            serde_json::from_value(serde_json::json!({ "version": "0.12.0" })).unwrap();
        assert_eq!(partial.put_off, UpdatePutOff::Open);
    }
}
