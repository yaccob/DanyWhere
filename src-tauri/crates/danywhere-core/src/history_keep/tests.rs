use super::*;

const DAY: i64 = DAY_SECONDS;
const YEAR: i64 = 365 * DAY;
/// 2026-12-21 12:00 UTC.
const NOW: i64 = 1_797_854_400;

fn signs() -> InstallSigns {
    InstallSigns {
        settings_file_new: true,
        history_was_there: Some(false),
        other_traces: false,
    }
}

#[test]
fn a_new_installation_keeps_entries_for_90_days() {
    assert_eq!(for_new_installation(signs()), Some(HistoryKeepFor::Days90));
}

#[test]
fn any_sign_of_an_earlier_danywhere_leaves_the_setting_alone() {
    let cases = [
        InstallSigns {
            settings_file_new: false,
            ..signs()
        },
        InstallSigns {
            history_was_there: Some(true),
            ..signs()
        },
        InstallSigns {
            history_was_there: None,
            ..signs()
        },
        InstallSigns {
            other_traces: true,
            ..signs()
        },
    ];
    for case in cases {
        assert_eq!(for_new_installation(case), None, "{case:?}");
    }
}

#[test]
fn a_setting_missing_from_the_file_reads_as_for_ever() {
    assert_eq!(HistoryKeepFor::default(), HistoryKeepFor::Forever);
    assert_eq!(HistoryKeepFor::Forever.days(), None);
    let read: HistoryKeepFor = serde_json::from_str("\"days_90\"").unwrap();
    assert_eq!(read, HistoryKeepFor::Days90);
    for keep in [
        HistoryKeepFor::Forever,
        HistoryKeepFor::Year1,
        HistoryKeepFor::Days90,
        HistoryKeepFor::Days30,
        HistoryKeepFor::Days7,
    ] {
        let written = serde_json::to_string(&keep).unwrap();
        assert_eq!(
            serde_json::from_str::<HistoryKeepFor>(&written).unwrap(),
            keep
        );
    }
}

#[test]
fn for_ever_deletes_nothing() {
    let clock = TrustedClock {
        trusted: NOW,
        uptime: Some(1000),
    };
    assert_eq!(clock.cutoff(NOW, HistoryKeepFor::Forever), None);
}

#[test]
fn the_first_note_starts_at_the_newest_entry_never_later_than_now() {
    let up = Some(Duration::from_secs(50));
    assert_eq!(TrustedClock::advance(None, NOW, up, None).trusted, NOW);
    assert_eq!(
        TrustedClock::advance(None, NOW, up, Some(NOW - DAY)).trusted,
        NOW - DAY
    );
    // An entry from the future (made while the clock was ahead) doesn't
    // move it past now.
    assert_eq!(
        TrustedClock::advance(None, NOW, up, Some(NOW + YEAR)).trusted,
        NOW
    );
}

#[test]
fn the_clock_runs_with_the_system_s_time() {
    let start = TrustedClock {
        trusted: NOW,
        uptime: Some(3_600),
    };
    let later = TrustedClock::advance(
        Some(start),
        NOW + 2 * DAY,
        Some(Duration::from_secs((3_600 + 2 * DAY) as u64)),
        None,
    );
    assert_eq!(later.trusted, NOW + 2 * DAY);
    assert_eq!(
        later.cutoff(NOW + 2 * DAY, HistoryKeepFor::Days7),
        Some(NOW + 2 * DAY - 7 * DAY)
    );
}

#[test]
fn a_clock_set_a_year_forward_while_the_app_runs_deletes_nothing_young() {
    let start = TrustedClock {
        trusted: NOW,
        uptime: Some(3_600),
    };
    // An hour later the computer's clock says a year and an hour.
    let now = NOW + YEAR + 3_600;
    let later = TrustedClock::advance(Some(start), now, Some(Duration::from_secs(7_200)), None);
    assert_eq!(later.trusted, NOW + 3_600);
    // An entry of yesterday stays with every limit.
    for keep in [
        HistoryKeepFor::Year1,
        HistoryKeepFor::Days90,
        HistoryKeepFor::Days30,
        HistoryKeepFor::Days7,
    ] {
        let cutoff = later.cutoff(now, keep).unwrap();
        assert!(cutoff < NOW - DAY, "{keep:?}: {cutoff}");
    }
}

#[test]
fn a_clock_set_a_year_forward_while_the_computer_was_off_deletes_nothing_young() {
    let start = TrustedClock {
        trusted: NOW,
        uptime: Some(10 * DAY),
    };
    // Restarted: the system has run for ten minutes, the clock says a year.
    let now = NOW + YEAR;
    let later = TrustedClock::advance(Some(start), now, Some(Duration::from_secs(600)), None);
    assert_eq!(later.trusted, NOW + 600);
    let cutoff = later.cutoff(now, HistoryKeepFor::Days7).unwrap();
    assert_eq!(cutoff, NOW + 600 - 7 * DAY);
}

#[test]
fn a_clock_set_a_year_back_deletes_nothing_and_loses_no_time() {
    let start = TrustedClock {
        trusted: NOW,
        uptime: Some(3_600),
    };
    let now = NOW - YEAR;
    let back = TrustedClock::advance(Some(start), now, Some(Duration::from_secs(7_200)), None);
    // It doesn't go back with the clock, nor stand still: it runs on with
    // the system's time…
    assert_eq!(back.trusted, NOW + 3_600);
    // …but nothing is old by a clock a year behind.
    assert_eq!(
        back.cutoff(now, HistoryKeepFor::Days7),
        Some(NOW - YEAR - 7 * DAY)
    );
    // Once the clock is right again, it has counted the time in between.
    let right = TrustedClock::advance(
        Some(back),
        NOW + 3 * DAY,
        Some(Duration::from_secs((7_200 + 3 * DAY) as u64)),
        None,
    );
    assert_eq!(right.trusted, NOW + 3_600 + 3 * DAY);
    assert_eq!(
        right.cutoff(NOW + 3 * DAY, HistoryKeepFor::Days7),
        Some(NOW + 3 * DAY - 7 * DAY)
    );
}

/// The review's case: a dictation while the clock is a year behind (an
/// empty CMOS battery, a virtual machine, a clock set by hand), then the
/// clock set right. The entry's time by the computer's clock is a year
/// old; it is noted at History's own clock and stays.
#[test]
fn an_entry_made_while_the_clock_was_a_year_behind_stays_once_the_clock_is_right() {
    for (keep, days_behind) in [
        (HistoryKeepFor::Days7, 0),
        (HistoryKeepFor::Days90, 0),
        // A clock behind for longer than the limit, with dictations all
        // the while: the one made at its end is still young.
        (HistoryKeepFor::Days7, 100),
        (HistoryKeepFor::Days90, 100),
    ] {
        let up = |seconds: i64| Some(Duration::from_secs(seconds as u64));
        let start = TrustedClock::advance(None, NOW, up(100), Some(NOW - 10));
        // The clock goes a year back; days later somebody dictates.
        let behind = days_behind * DAY;
        let made = NOW - YEAR + 200 + behind;
        let noted = TrustedClock::advance(Some(start), made, up(300 + behind), None);
        assert!(!aged_beyond(
            made,
            Some(noted.trusted),
            noted.cutoff(made, keep).unwrap()
        ));
        // Set right a minute later.
        let now = NOW + 360 + behind;
        let right = TrustedClock::advance(Some(noted), now, up(360 + behind), None);
        let cutoff = right.cutoff(now, keep).unwrap();
        assert!(
            !aged_beyond(made, Some(noted.trusted), cutoff),
            "{keep:?}, {days_behind} days behind: an entry a minute old went"
        );
        // It goes once it is old by History's clock.
        let later = now + keep.seconds().unwrap() + DAY;
        let old = TrustedClock::advance(
            Some(right),
            later,
            up(360 + behind + keep.seconds().unwrap() + DAY),
            None,
        );
        assert!(aged_beyond(
            made,
            Some(noted.trusted),
            old.cutoff(later, keep).unwrap()
        ));
    }
}

#[test]
fn an_entry_from_before_the_note_is_judged_by_its_time_alone() {
    let cutoff = NOW - 90 * DAY;
    assert!(aged_beyond(cutoff - 1, None, cutoff));
    assert!(!aged_beyond(cutoff, None, cutoff));
    // Noted, it goes only where both are before the cutoff.
    assert!(aged_beyond(cutoff - 10, Some(cutoff - 1), cutoff));
    assert!(!aged_beyond(cutoff - 10, Some(cutoff), cutoff));
    assert!(!aged_beyond(cutoff, Some(cutoff - 10), cutoff));
}

#[test]
fn without_a_reading_of_the_system_s_time_the_clock_stands_still() {
    let start = TrustedClock {
        trusted: NOW,
        uptime: None,
    };
    let later = TrustedClock::advance(Some(start), NOW + YEAR, None, None);
    assert_eq!(later.trusted, NOW);
}
