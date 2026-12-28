//! What a press of a key comes to that counts as down, where nobody heard it
//! go up and nothing says whether the press is a repeat ([`Again`]).

use super::*;

/// The events of `given`, each press meaning `again` if its key is down.
fn events(again: Again, given: &[Report]) -> Vec<String> {
    let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
    let mut told = Vec::new();
    for report in given {
        let now = report.at_ms;
        reports.press(report.clone(), again);
        told.extend(std::iter::from_fn(|| reports.next(now, |_| Some(HOLD))));
    }
    told.extend(std::iter::from_fn(|| reports.next(100_000, |_| Some(HOLD))));
    told.iter().map(line).collect()
}

const F2: [&str; 2] = ["0 press f2", "300 hold f2"];

#[test]
fn held_on_the_release_is_the_one_that_was_missing() {
    let given = [
        down(0, "f2"),
        down(5_000, "shift+f2"),
        up(5_060, "shift+f2"),
    ];
    assert_eq!(
        events(Again::TheMissingRelease { after_ms: QUIET_MS }, &given),
        [F2[0], F2[1], "5060 release f2"]
    );
}

#[test]
fn the_lost_release_comes_first_once_the_key_was_quiet() {
    let after_ms = QUIET_MS;
    let at = |at: u64| [down(0, "shift+f2"), down(at, "f2"), up(at + 60, "f2")];
    let again = Again::ReleaseFirst { after_ms };
    assert_eq!(
        events(again, &at(400)),
        [
            "0 press shift+f2",
            "300 hold shift+f2",
            "400 release shift+f2 (lost)",
            "400 press f2",
            "460 release f2",
        ]
    );
    // It may be the key itself, whose modifier went up.
    let soon = events(again, &at(QUIET_MS - 1));
    assert_eq!(soon.len(), 3, "{soon:?}");
}

/// A key held on for minutes is repeated all the while, by whoever lets
/// repeats through: however long ago it went down, no repeat is a press.
#[test]
fn a_repeat_is_no_press_however_long_the_key_is_held() {
    for again in [
        Again::HeldOn,
        Again::TheMissingRelease { after_ms: QUIET_MS },
        Again::ReleaseFirst { after_ms: QUIET_MS },
        Again::AtItsRelease,
        Again::Anew,
        Again::PassedOver,
        Again::OnlyTheRelease { after_ms: QUIET_MS },
    ] {
        for name in ["f2", "shift+f2"] {
            let mut given = vec![down(0, "shift+f2")];
            given.extend((1..300).map(|nr| down(nr * 90, name)));
            given.push(up(27_000, name));
            assert_eq!(
                events(again, &given),
                [
                    "0 press shift+f2",
                    "300 hold shift+f2",
                    "27000 release shift+f2"
                ],
                "{again:?}, {name}"
            );
        }
    }
}

#[test]
fn pressed_anew_the_hold_time_counts_from_there() {
    let given = |up_at| [down(0, "f3"), down(5_000, "f3"), up(up_at, "f3")];
    let first = ["0 press f3", "300 hold f3", "5000 again f3"];
    let tapped = events(Again::Anew, &given(5_060));
    assert_eq!(tapped[..3], first);
    assert_eq!(tapped[3..], ["5060 release f3"]);
    let held = events(Again::Anew, &given(5_700));
    assert_eq!(held[..3], first);
    assert_eq!(held[3..], ["5300 hold f3", "5700 release f3"]);
}

#[test]
fn a_press_passed_over_leaves_the_key_held() {
    let given = |up_at| [down(0, "f1"), down(5_000, "ctrl+f1"), up(up_at, "ctrl+f1")];
    let only = ["0 press f1", "300 hold f1"];
    assert_eq!(events(Again::PassedOver, &given(5_060)), only);
    assert_eq!(events(Again::PassedOver, &given(9_000)), only);
}

/// A key drawn to end the recording must not cut off what is said while it is
/// down.
#[test]
fn a_press_can_wait_for_its_release() {
    let given = [
        down(0, "ctrl+f1"),
        down(5_000, "shift+f1"),
        up(5_900, "shift+f1"),
    ];
    assert_eq!(
        events(Again::AtItsRelease, &given),
        [
            "0 press ctrl+f1",
            "300 hold ctrl+f1",
            "5900 release ctrl+f1 (lost)",
            "5900 press shift+f1",
            "5900 release shift+f1",
        ]
    );
}

#[test]
fn a_press_can_be_only_the_lost_release() {
    let given = [
        down(0, "ctrl+f1"),
        down(5_000, "f1"),
        up(5_900, "f1"),
        down(8_000, "f1"),
        up(8_060, "f1"),
    ];
    assert_eq!(
        events(Again::OnlyTheRelease { after_ms: QUIET_MS }, &given),
        [
            "0 press ctrl+f1",
            "300 hold ctrl+f1",
            "5900 release ctrl+f1 (lost)",
            "8000 press f1",
            "8060 release f1",
        ]
    );
}

/// A library that makes up for a release it missed reports it with the next
/// press of that main key, at the same moment; elsewhere two such reports are
/// the system's repeat of a key held on.
#[test]
fn a_release_noticed_with_the_next_press_is_one() {
    let told = |notices: bool, waits: Waits, next: &str| {
        let mut reports = KeyReports::new(LostRelease::StillHeld);
        reports.notices_lost_releases(notices);
        reports.set_waits([("ctrl+f1", waits)]);
        for report in [
            down(0, "ctrl+f1"),
            up(400, "ctrl+f1"),
            down(400, next),
            up(900, next),
        ] {
            reports.report(report);
        }
        take(&mut reports, 2_000, None)
    };
    let both = |next: &str| {
        let next = [format!("400 press {next}"), format!("900 release {next}")];
        let first = ["0 press ctrl+f1", "400 release ctrl+f1"].map(String::from);
        [first, next].concat()
    };
    let held_on = ["0 press ctrl+f1", "900 release ctrl+f1"];
    let alone = ["0 press ctrl+f1", "400 release ctrl+f1"];
    for next in ["f1", "ctrl+f1"] {
        assert_eq!(told(false, Waits::Short, next), held_on);
        assert_eq!(told(false, Waits::Long, next), held_on);
        assert_eq!(told(false, Waits::No, next), alone);
        assert_eq!(told(true, Waits::Short, next), both(next));
        assert_eq!(told(true, Waits::No, next), both(next));
    }
    // Pressed again, the key that holds the recording holds it on; another
    // combination on it was pressed for that recording, which is over.
    assert_eq!(told(true, Waits::Long, "ctrl+f1"), held_on);
    assert_eq!(told(true, Waits::Long, "f1"), alone);
}

/// A key let go of, by a cancel or an end, goes up as any other: a press right
/// after that is one, though the workflow hears nothing of the release.
#[test]
fn a_key_let_go_of_that_goes_up_can_be_pressed_at_once() {
    for (at, next) in [(900, "ctrl+f1"), (900, "f1"), (901, "ctrl+f1"), (901, "f1")] {
        let mut reports = KeyReports::new(LostRelease::ReleaseFirst);
        reports.notices_lost_releases(true);
        reports.set_waits([]);
        reports.report(down(0, "ctrl+f1"));
        assert_eq!(take(&mut reports, 500, None), ["0 press ctrl+f1"]);
        reports.let_go_all();
        reports.report(up(900, "ctrl+f1"));
        assert_eq!(take(&mut reports, 900, None), [""; 0]);
        reports.report(down(at, next));
        assert_eq!(take(&mut reports, at, None), [format!("{at} press {next}")]);
        reports.report(up(1_500, next));
        assert_eq!(
            take(&mut reports, 2_000, None),
            [format!("1500 release {next}")]
        );
    }
}

/// While the instruction is recorded, the release of a key the library holds
/// back ends it no sooner than that of any other: what is pressed right after it
/// is still pressed during that. Else the library's word counts at once.
#[test]
fn a_key_held_back_waits_only_where_the_caller_says_so() {
    for (waits, first) in [(true, "1020 press x"), (false, "1000 release f2")] {
        let mut reports = KeyReports::new(LostRelease::StillHeld);
        reports.waits_though_held_back(waits);
        reports.set_waits([("f2", Waits::Long)]);
        for report in [held_back(0, "f2"), up(1_000, "f2"), down(1_020, "x")] {
            reports.report(report);
        }
        let events = take(&mut reports, 1_100, None);
        assert_eq!(events.len(), 3, "{events:?}");
        assert_eq!(events[1], first);
    }
}

/// ⌃Space holds a recording, and ⇧ is tapped meanwhile: that is another
/// combination too, and may be one the workflow knows.
#[test]
fn a_modifier_tapped_while_the_key_is_held_is_no_release() {
    for (at, ends) in [(1_000, "2000"), (4_000, "4060")] {
        let mut reports = KeyReports::new(LostRelease::StillHeld);
        reports.set_waits([("ctrl+space", Waits::Long)]);
        let after_ms = LONG_QUIET_MS;
        for report in [
            down(0, "ctrl+space"),
            down(at, "ctrl+shift+space"),
            up(at + 60, "ctrl+shift+space"),
            up(at.max(1_000) + 1_000, "ctrl+space"),
        ] {
            reports.press(report, Again::TheMissingRelease { after_ms });
        }
        let events = take(&mut reports, 10_000, None);
        assert_eq!(events[1], format!("{ends} release ctrl+space"));
        assert_eq!(events.len(), 2, "{events:?}");
    }
}

#[test]
fn where_each_press_counts_none_takes_a_release_back() {
    for (each, presses) in [(true, 2), (false, 1)] {
        for gap in [0, 3, 10, 14] {
            let mut reports = KeyReports::new(LostRelease::StillHeld);
            reports.each_press_counts(each);
            reports.set_waits([("ctrl+f1", Waits::Short)]);
            for report in [
                down(0, "ctrl+f1"),
                up(130, "ctrl+f1"),
                down(130 + gap, "ctrl+f1"),
                up(400, "ctrl+f1"),
            ] {
                reports.report(report);
            }
            let events = take(&mut reports, 1_000, None);
            let count = events
                .iter()
                .filter(|event| event.contains("press"))
                .count();
            assert_eq!(count, presses, "{gap} ms: {events:?}");
        }
    }
}

#[test]
fn before_its_hold_time_too_a_key_can_go_up_only_by_itself() {
    for (only, ends) in [(true, "250"), (false, "120")] {
        let mut reports = KeyReports::new(LostRelease::StillHeld);
        reports.only_its_own_release(only);
        reports.set_waits([("ctrl+space", Waits::Short)]);
        for report in [
            down(0, "ctrl+space"),
            down(60, "ctrl+shift+space"),
            up(120, "ctrl+shift+space"),
            up(250, "ctrl+space"),
        ] {
            reports.report(report);
        }
        let events = take(&mut reports, 1_000, None);
        assert_eq!(events[1], format!("{ends} release ctrl+space"));
        assert_eq!(events.len(), 2, "{events:?}");
    }
}

#[test]
fn a_press_can_be_the_release_of_every_key() {
    let after_ms = QUIET_MS;
    let mut reports = KeyReports::new(LostRelease::StillHeld);
    reports.set_waits([("f2", Waits::Long), ("f3", Waits::No)]);
    for report in [
        down(0, "f2"),
        down(1_000, "f3"),
        down(300_000, "shift+f2"),
        up(300_060, "shift+f2"),
    ] {
        reports.press(report, Again::EveryMissingRelease { after_ms });
    }
    let events = take(&mut reports, 400_000, None);
    assert_eq!(
        events[2..],
        ["300060 release f3", "300060 release f2"].map(String::from)
    );
    assert!(reports.down().is_empty());
}
