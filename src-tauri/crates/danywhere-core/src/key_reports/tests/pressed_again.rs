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
        events(Again::HeldOn, &given),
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
        Again::ReleaseFirst { after_ms: QUIET_MS },
        Again::Instead,
        Again::Anew,
        Again::PassedOver,
        Again::PassedOverIfTapped { hold_ms: HOLD },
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
fn instead_of_the_lost_release_only_the_press_counts() {
    let given = [
        down(0, "f2"),
        down(5_000, "shift+f2"),
        up(5_060, "shift+f2"),
    ];
    assert_eq!(
        events(Again::Instead, &given),
        [
            F2[0],
            F2[1],
            "5000 gone f2",
            "5000 press shift+f2",
            "5060 release shift+f2",
        ]
    );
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
    let if_tapped = Again::PassedOverIfTapped { hold_ms: HOLD };
    assert_eq!(events(if_tapped, &given(5_060)), only);
    assert_eq!(
        events(if_tapped, &given(5_300)),
        [only[0], only[1], "5300 release f1"]
    );
}

#[test]
fn whoever_asks_is_told_that_a_press_was_passed_over() {
    let mut reports = KeyReports::new(LostRelease::StillHeld);
    for report in [down(0, "f1"), down(5_000, "ctrl+f1")] {
        reports.press(report, Again::PassedOver);
        while reports.next(5_000, |_| None).is_some() {}
    }
    assert!(!reports.was_passed_over("shift+f1"), "it is under way");
    reports.report(up(5_060, "ctrl+f1"));
    assert_eq!(reports.next(6_000, |_| None), None);
    assert!(reports.was_passed_over("shift+f1"));
    assert_eq!(reports.down(), ["f1"]);
}
